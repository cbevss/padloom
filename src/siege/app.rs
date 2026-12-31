//! The window of the application overlay: the whole tracker over the game. The window belongs to
//! Padloom's own user interface, which draws in it (`ui::over`); here it is put on the game's
//! screen, given the keyboard and taken away again. That is done on a thread of its own, for
//! while Padloom sits in the tray its own window has nothing to wake it.

use super::cfg::{Cfg, Which};
use super::windows::primary_down;
use super::{keys, show, spot};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, RDW_UPDATENOW, RedrawWindow};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// What the window is called, for it to be found. Not to be mixed up with Padloom's main one.
pub const TITLE: &str = "Padloom for Siege";
/// The least room its pages can be used in, in measures of its own.
pub const LEAST: [f32; 2] = [960.0, 600.0];

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// How many dots one of its measures takes.
static SCALE: AtomicU32 = AtomicU32::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);

/// How many dots one of its measures takes on the screen it is on.
pub fn scale() -> f32 {
    match f32::from_bits(SCALE.load(Ordering::Relaxed)) {
        s if s > 0.0 => s,
        _ => 1.0,
    }
}

/// Whether it is on screen right now.
pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// Whether it is in front, with the keyboard.
pub fn in_front() -> bool {
    shown() && unsafe { GetForegroundWindow() } as isize == WINDOW.load(Ordering::Relaxed)
}

/// Whether there is anything to have it for: Siege on this PC.
pub fn wanted() -> bool {
    static SIEGE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SIEGE.get_or_init(|| std::env::var_os("PADLOOM_NOTE_SHOW").is_some() || crate::replay::folder(false).is_some())
}

pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-app".into()).spawn(run);
    });
}

/// Where the window goes and how large it is there, in dots: never larger than the screen, and
/// never so small that its pages don't fit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stand {
    pub at: [i32; 2],
    pub size: [i32; 2],
    /// How many dots its width and height are written down in.
    pub unit: f32,
    /// How many dots a measure of its pages takes: the same, but for the size of its letters.
    pub scale: f32,
}

pub fn stand(c: &Cfg, s: &spot::Screen) -> Stand {
    let unit = spot::unit(c, s);
    // On a small screen its letters give way before its room does.
    let most = [s.wide() * 0.98, s.high() * 0.98];
    let look = c.look(Which::App);
    let own = (unit * look.scale).min(most[0] / LEAST[0]).min(most[1] / LEAST[1]);
    let size = [(c.app.wide.max(LEAST[0]) * own).min(most[0]), (c.app.high.max(LEAST[1]) * own).min(most[1])];
    let at = spot::stand(&spot::spots(&c.place, s).app, s.area, size, unit, c.place.inside);
    // Larger letters take room from the pages, not from the game; as far as there is any.
    let scale = (own * look.letters).min(size[0] / LEAST[0]).min(size[1] / LEAST[1]);
    Stand { at, size: size.map(|v| v.round() as i32), unit: own, scale }
}

/// Where the window ends up when its shape is to stay as it was: what was pulled furthest says how
/// large it gets, and the edge across from it stays where it is.
fn shaped(c: &Cfg, s: &spot::Screen, was: &Stand, at: [i32; 2], size: [i32; 2]) -> ([i32; 2], [i32; 2]) {
    if !c.place.aspect || size == was.size {
        return (at, size);
    }
    let (old, new) = (was.size.map(|v| v as f32), size.map(|v| v as f32));
    let by = |n: usize| new[n] / old[n].max(1.0);
    let much = match (size[0] != was.size[0], size[1] != was.size[1]) {
        (true, true) => (old[0] * new[0] + old[1] * new[1]) / (old[0] * old[0] + old[1] * old[1]).max(1.0),
        (true, false) => by(0),
        _ => by(1),
    };
    let least = (LEAST[0] * was.unit / old[0]).max(LEAST[1] * was.unit / old[1]).min(1.0);
    let most = (s.wide() * 0.98 / old[0]).min(s.high() * 0.98 / old[1]).max(least);
    let now = old.map(|v| (v * much.clamp(least, most)).round() as i32);
    // It was the left or the upper edge that went when its place did.
    let from = |n: usize| if at[n] != was.at[n] { at[n] + size[n] - now[n] } else { at[n] };
    ([from(0), from(1)], now)
}

/// What is to be written down once the window was dragged or its edge was: its size in measures
/// of its own, and its place.
pub fn moved(c: &mut Cfg, s: &spot::Screen, was: &Stand, at: [i32; 2], size: [i32; 2]) {
    if size != was.size && c.app.keep_size && !c.app.lock_size {
        (c.app.wide, c.app.high) = (size[0] as f32 / was.unit, size[1] as f32 / was.unit);
    }
    if at != was.at && c.app.keep_spot && !c.app.lock_spot {
        let mut spots = spot::spots(&c.place, s);
        spots.app = spot::dropped(&spots.app, s.area, size.map(|v| v as f32), at);
        spot::set_spots(&mut c.place, s, spots);
    }
}

/// The window, once Padloom's user interface has made it.
fn find() -> HWND {
    let known = WINDOW.load(Ordering::Relaxed) as HWND;
    if !known.is_null() && unsafe { IsWindow(known) } != 0 {
        return known;
    }
    let title: Vec<u16> = TITLE.encode_utf16().chain([0]).collect();
    let mut last = std::ptr::null_mut();
    loop {
        last = unsafe { FindWindowExW(std::ptr::null_mut(), last, std::ptr::null(), title.as_ptr()) };
        let mut owner = 0;
        if last.is_null() || unsafe { GetWindowThreadProcessId(last, &mut owner) } != 0 && owner == unsafe { GetCurrentProcessId() } {
            break;
        }
    }
    if !last.is_null() {
        crate::platform::bare_window(last as isize);
    }
    WINDOW.store(last as isize, Ordering::Relaxed);
    last
}

fn place_of(w: HWND) -> [[i32; 2]; 2] {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(w, &mut r) };
    [[r.left, r.top], [r.right - r.left, r.bottom - r.top]]
}

/// Gives the window the keyboard. Windows only lets a program do that right after a key was
/// pressed for it, so where it refuses, a tap of Alt says that one was.
pub(super) fn to_front(w: HWND) {
    // Dev aid: tried out beside a game, it leaves the keyboard where it is.
    if std::env::var_os("PADLOOM_NOTES_OTHER_SCREEN").is_some() {
        return;
    }
    unsafe {
        if SetForegroundWindow(w) != 0 && GetForegroundWindow() == w {
            return;
        }
        let tap = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LMENU, wScan: 0, dwFlags: KEYEVENTF_EXTENDEDKEY | flags, time: 0, dwExtraInfo: 0 } } };
        let both = [tap(0), tap(KEYEVENTF_KEYUP)];
        SendInput(2, both.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        SetForegroundWindow(w);
    }
}

/// The dark sheet behind the window. The mouse goes through it.
struct Sheet(HWND, Option<([i32; 4], u8)>);

impl Sheet {
    fn new() -> Self {
        let class: Vec<u16> = "PadloomDim\0".encode_utf16().collect();
        Sheet(
            unsafe {
                let module = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: module, lpszClassName: class.as_ptr(), hbrBackground: GetStockObject(BLACK_BRUSH), ..std::mem::zeroed() };
                RegisterClassW(&wc);
                CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null())
            },
            None,
        )
    }

    /// Hears what Windows and other programs tell every window. Whoever asks all of them
    /// something waits for the answer, so it has to be done while it is hidden too.
    fn listen(&self) {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, self.0, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    fn put(&mut self, to: Option<([i32; 4], u8)>, under: HWND) {
        unsafe {
            if self.0.is_null() || self.1 == to {
                return;
            }
            self.1 = to;
            match to {
                Some((a, much)) => {
                    SetLayeredWindowAttributes(self.0, 0, much, LWA_ALPHA);
                    SetWindowPos(self.0, under, a[0], a[1], a[2] - a[0], a[3] - a[1], SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                None => {
                    ShowWindow(self.0, SW_HIDE);
                }
            }
        }
    }
}

/// Both windows are painted on one thread, and Windows always has the upper one go first: while
/// something moves in the overlay, Padloom's own window would never get its turn, and with it
/// all that is seen to there. Asked for from here it does, before anything else.
fn turn_for_others(own: HWND) {
    unsafe extern "system" fn each(w: HWND, own: LPARAM) -> BOOL {
        if w as LPARAM != own && unsafe { IsWindowVisible(w) } != 0 {
            unsafe { RedrawWindow(w, std::ptr::null(), std::ptr::null_mut(), RDW_UPDATENOW) };
        }
        1
    }
    unsafe { EnumThreadWindows(GetWindowThreadProcessId(own, std::ptr::null_mut()), Some(each), own as LPARAM) };
}

/// While the window is closed the page it was left on may be kept up to date: only when that is
/// wanted, and only while Siege runs.
fn keep_up() {
    let _ = std::thread::Builder::new().name("padloom-keep-up".into()).spawn(|| loop {
        std::thread::sleep(Duration::from_secs(5));
        if !super::now().app.idle && !show::app_open() && spot::game().is_some() {
            crate::tracker::keep_up();
        }
    });
}

fn run() {
    const ASYNC: SET_WINDOW_POS_FLAGS = SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE;
    let mut sheet = Sheet::new();
    let mut up: Option<Stand> = None;
    let (mut dragged, mut pressed, mut tries) = (false, false, 0);
    let mut settled = Instant::now();
    let mut turn = Instant::now();
    keep_up();
    loop {
        let c = super::now();
        let open = show::app_stays(&c);
        sheet.listen();
        if !open && up.is_none() {
            // Its key is waited for: it has to be there at once.
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }
        let w = find();
        if w.is_null() {
            // The user interface hasn't got round to it yet.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        if !open {
            sheet.put(None, w);
            // The game gets the keyboard back, unless the player went on to something else.
            if unsafe { GetForegroundWindow() } == w {
                keys::back_to_game();
            }
            unsafe { SetWindowPos(w, std::ptr::null_mut(), 0, 0, 0, 0, SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | ASYNC) };
            SHOWN.store(false, Ordering::Relaxed);
            keys::set_own(0);
            up = None;
            continue;
        }
        let screen = spot::screen(&c);
        let to = stand(&c, &screen);
        let held = primary_down();
        let put = |to: &Stand, show| unsafe { SetWindowPos(w, HWND_TOPMOST, to.at[0], to.at[1], to.size[0], to.size[1], ASYNC | show) };
        match up {
            None => {
                SCALE.store(to.scale.to_bits(), Ordering::Relaxed);
                keys::set_own(w as isize);
                put(&to, SWP_SHOWWINDOW);
                SHOWN.store(true, Ordering::Relaxed);
                to_front(w);
                (up, tries, settled, dragged) = (Some(to), 0, Instant::now(), false);
            }
            Some(was) => {
                let [at, size] = place_of(w);
                let there = at == was.at && size == was.size;
                if to != was && !held && !dragged {
                    // Its settings were changed, or the game went to another screen.
                    SCALE.store(to.scale.to_bits(), Ordering::Relaxed);
                    put(&to, 0);
                    (up, tries, settled) = (Some(to), 0, Instant::now());
                } else if !there && held {
                    dragged = true;
                } else if dragged && !held {
                    // Let go of: that is where it stays, and how large.
                    dragged = false;
                    let on = screen.clone();
                    let there = (at, size);
                    let (at, size) = shaped(&c, &screen, &was, at, size);
                    super::change(true, move |c| moved(c, &on, &was, at, size));
                    let now = stand(&super::now(), &screen);
                    // Where it isn't to be kept it stays for now, until it is opened again.
                    let stays = Stand { at, size, ..now };
                    if (at, size) != there {
                        put(&stays, 0);
                    }
                    up = Some(stays);
                    if now.at != at || now.size != size {
                        let kept = super::now();
                        if (kept.app.keep_spot || at == was.at) && (kept.app.keep_size || size == was.size) {
                            put(&now, 0);
                            up = Some(now);
                        }
                    }
                    settled = Instant::now();
                } else if !there && tries < 4 && settled.elapsed() > Duration::from_millis(120) {
                    // Windows made it another size on its way to a screen with other letters.
                    put(&was, 0);
                    (tries, settled) = (tries + 1, Instant::now());
                }
            }
        }
        // Darkness only while the player looks at it, not over whatever they went on to.
        let front = unsafe { GetForegroundWindow() } == w;
        sheet.put((c.app.dim && front).then(|| (screen.area, (c.app.dim_by.clamp(0.0, 1.0) * 255.0) as u8)), w);
        if c.app.outside && held && !pressed && settled.elapsed() > Duration::from_millis(250) {
            let ([x, y], [at, size]) = (super::windows::pointer(), place_of(w));
            if x < at[0] || y < at[1] || x >= at[0] + size[0] || y >= at[1] + size[1] {
                show::set_app(false);
            }
        }
        pressed = held;
        if turn.elapsed() > Duration::from_millis(200) {
            turn = Instant::now();
            turn_for_others(w);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::siege::cfg::Nine;

    fn screen(x: i32, y: i32, w: i32, h: i32) -> spot::Screen {
        spot::Screen { name: "one".into(), area: [x, y, x + w, y + h], main: false }
    }

    #[test]
    fn it_opens_in_the_middle_of_the_games_screen_with_the_game_around_it() {
        let c = Cfg::default();
        let s = stand(&c, &screen(0, 0, 1920, 1080));
        assert_eq!((s.size, s.at, s.scale), ([1420, 875], [250, 103], 1.0));
        for (x, y, w, h) in [(0, 0, 1280, 720), (-1366, 0, 1366, 768), (0, -1600, 2560, 1600), (1920, 0, 3440, 1440), (0, 0, 3840, 2160), (1920, -400, 1080, 1920)] {
            let on = screen(x, y, w, h);
            let s = stand(&c, &on);
            assert!(s.at[0] >= x && s.at[1] >= y && s.at[0] + s.size[0] <= x + w && s.at[1] + s.size[1] <= y + h, "{on:?} {s:?}");
            // There is always the room its pages need.
            assert!(s.size[0] as f32 / s.scale >= LEAST[0] - 1.0 && s.size[1] as f32 / s.scale >= LEAST[1] - 1.0, "{on:?} {s:?}");
        }
    }

    #[test]
    fn larger_letters_leave_the_window_as_large_as_it_was() {
        let (mut c, on) = (Cfg::default(), screen(0, 0, 1920, 1080));
        let was = stand(&c, &on);
        c.looks.linked = false;
        c.looks.app.letters = 1.2;
        let now = stand(&c, &on);
        assert_eq!((now.size, now.at, now.unit), (was.size, was.at, was.unit));
        assert!((now.scale - 1.2 * was.scale).abs() < 1e-4);
        // Dragging it afterwards writes down the size it has, not one that grew.
        moved(&mut c, &on, &now, now.at, [1500, 900]);
        assert_eq!(stand(&c, &on).size, [1500, 900]);
        // And there is still room for its pages.
        c.looks.app.letters = 1.3;
        let s = stand(&c, &screen(0, 0, 1280, 720));
        assert!(s.size[0] as f32 / s.scale >= LEAST[0] - 1.0 && s.size[1] as f32 / s.scale >= LEAST[1] - 1.0);
    }

    #[test]
    fn its_shape_stays_when_that_is_wanted() {
        let (mut c, on) = (Cfg::default(), screen(0, 0, 1920, 1080));
        c.place.aspect = false;
        let was = stand(&c, &on);
        assert_eq!((was.at, was.size), ([250, 103], [1420, 875]));
        assert_eq!(shaped(&c, &on, &was, was.at, [1600, 875]), (was.at, [1600, 875]));
        c.place.aspect = true;
        let near = |size: [i32; 2]| (size[0] as f32 / size[1] as f32 - 1420.0 / 875.0).abs() < 0.003;
        // The right edge: the other one stays. The left one: the right stays.
        let (at, size) = shaped(&c, &on, &was, was.at, [1600, 875]);
        assert!(at == was.at && size[0] == 1600 && near(size), "{at:?} {size:?}");
        let (at, size) = shaped(&c, &on, &was, [150, 103], [1520, 875]);
        assert!(at == [150, 103] && size[0] == 1520 && near(size), "{at:?} {size:?}");
        let (at, size) = shaped(&c, &on, &was, [100, 53], [1570, 925]);
        assert!(near(size) && [at[0] + size[0], at[1] + size[1]] == [1670, 978], "{at:?} {size:?}");
        // Never so small that its pages don't fit, nor larger than the screen.
        for pulled in [[200, 875], [1420, 60], [300, 100], [1900, 3000], [9000, 875]] {
            let (_, size) = shaped(&c, &on, &was, was.at, pulled);
            assert!(near(size) && size[0] as f32 >= LEAST[0] * was.unit - 1.0 && size[1] as f32 >= LEAST[1] * was.unit - 1.0 && size[0] <= 1920 && size[1] <= 1080, "{pulled:?} {size:?}");
        }
        // Only moved, it is as large as it was.
        assert_eq!(shaped(&c, &on, &was, [10, 10], was.size), ([10, 10], was.size));
    }

    #[test]
    fn where_it_was_dragged_to_it_opens_again() {
        let mut c = Cfg::default();
        let on = screen(1920, 0, 2560, 1440);
        let was = stand(&c, &on);
        moved(&mut c, &on, &was, [2000, 90], [1700, 1000]);
        let now = stand(&c, &on);
        assert_eq!((now.size, now.unit), ([1700, 1000], was.unit));
        assert!((now.at[0] - 2000).abs() <= 1 && (now.at[1] - 90).abs() <= 1, "{now:?}");
        // Held fast it opens where it always did.
        let mut fast = Cfg::default();
        (fast.app.lock_spot, fast.app.lock_size) = (true, true);
        moved(&mut fast, &on, &was, [2000, 90], [1700, 1000]);
        assert_eq!((stand(&fast, &on), fast.place.spots.app.at), (was, Nine::Centre));
    }
}
