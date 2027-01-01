//! The mouse, while the player has it for the panels and the game hasn't. Siege hears every
//! movement and click itself, wherever they go and whether the pointer is to be seen or not, for
//! as long as it is in front; not even a hook that swallows them keeps them from it. So a window
//! nobody sees comes in front of it, as large as its screen and under the panels: the pointer is
//! back, a click beside the panels is no shot, and the game has both again the moment the player
//! lets go.

use super::cfg::Which;
use super::{keys, show, spot, windows};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, SendInput};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
const CLASS: &str = "PadloomHand";

pub fn is(window: isize) -> bool {
    window != 0 && window == WINDOW.load(Ordering::Relaxed)
}

/// Whether the player has the mouse, and the game hasn't, right now.
pub fn in_front() -> bool {
    is(unsafe { GetForegroundWindow() } as isize)
}

/// The same as another of Padloom's programs sees it.
pub fn named(window: isize) -> bool {
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(window as HWND, class.as_mut_ptr(), class.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&class[..n]) == CLASS
}

/// The window, once and for as long as Padloom runs; until the mouse is asked for it only waits.
pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-hand".into()).spawn(run);
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // The key that holds the scoreboard up is let go of here, and not in the game.
    crate::kbm::told(msg, w);
    match msg {
        // Pressed once more it would come over the panels.
        WM_MOUSEACTIVATE if in_front() => MA_NOACTIVATE as LRESULT,
        // Windows can be set to give the wheel to the window in front, not to the one under it.
        WM_MOUSEWHEEL => {
            windows::wheel([(l & 0xFFFF) as i16 as i32, (l >> 16 & 0xFFFF) as i16 as i32], (w >> 16 & 0xFFFF) as i16 as i32);
            0
        }
        // What is typed goes nowhere, and Alt with F4 closes neither this nor the game.
        WM_SYSCOMMAND | WM_SYSCHAR | WM_CLOSE => 0,
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

fn make() -> Option<HWND> {
    let class = crate::platform::wide(CLASS);
    let w = unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW), hbrBackground: GetStockObject(BLACK_BRUSH), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null())
    };
    if w.is_null() {
        return None;
    }
    // As faint as can be: with nothing at all of it the mouse would go through.
    unsafe { SetLayeredWindowAttributes(w, 0, 1, LWA_ALPHA) };
    Some(w)
}

/// Lays it over the game's screen, under the panels.
fn lay(w: HWND, area: [i32; 4]) {
    unsafe { SetWindowPos(w, HWND_TOPMOST, area[0], area[1], area[2] - area[0], area[3] - area[1], SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    windows::raise();
}

/// Takes the place in front, and says whether it has it. Windows only lets a program do that
/// which had the last input; a movement of the mouse by nothing at all counts as one.
fn come(w: HWND) -> bool {
    unsafe {
        if SetForegroundWindow(w) == 0 || GetForegroundWindow() != w {
            let still = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: 0, time: 0, dwExtraInfo: crate::output::INJECT_TAG } } };
            SendInput(1, &still, std::mem::size_of::<INPUT>() as i32);
            SetForegroundWindow(w);
        }
        GetForegroundWindow() == w
    }
}

/// Where the pointer is to begin with. One the player has put on the panel stays there. A hidden
/// one the game leaves anywhere: that goes to the middle of the scoreboard, or on the report's
/// title, where it opens no fight by itself.
pub fn begins(board: Option<[i32; 4]>, report: Option<[i32; 4]>, screen: [i32; 4], shown: Option<[i32; 2]>) -> [i32; 2] {
    let a = board.or(report).unwrap_or(screen);
    if let Some(at) = shown.filter(|p| (a[0]..a[2]).contains(&p[0]) && (a[1]..a[3]).contains(&p[1])) {
        return at;
    }
    let titled = board.is_none() && report.is_some();
    let (x, y) = ((a[0] + a[2]) / 2, if titled { a[1] + (a[2] - a[0]) * 9 / 100 } else { (a[1] + a[3]) / 2 });
    [x.clamp(screen[0], screen[2] - 1), y.clamp(screen[1], screen[3] - 1)]
}

/// How far taking the mouse, or giving it back, has come.
struct Taken {
    since: Instant,
    /// Where the game had the pointer, if it showed it.
    shown: Option<[i32; 2]>,
    /// It was in front.
    had: bool,
    /// The other way was tried.
    pressed: bool,
    /// Since when it isn't wanted any more.
    over: Option<Instant>,
}

/// Windows may refuse for a moment, as while another window comes in front. Halfway through the
/// application overlay's way is tried as well, and in the end it is let go of.
const TRIES: Duration = Duration::from_millis(250);

fn run() {
    let Some(w) = make() else { return };
    WINDOW.store(w as isize, Ordering::Relaxed);
    // Dev aid: tried out beside a game, it leaves the mouse where it is.
    let leaves = std::env::var_os("PADLOOM_NOTES_OTHER_SCREEN").is_some();
    let mut taken: Option<Taken> = None;
    let mut at = windows::pointer();
    loop {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, w, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
        // "Let go after" counts from the last movement.
        if std::mem::replace(&mut at, windows::pointer()) != at {
            show::touched();
        }
        let wanted = !leaves && show::hand();
        match &mut taken {
            None if wanted => {
                let shown = keys::pointer_shows().then_some(at);
                lay(w, spot::screen(&super::now()).area);
                taken = Some(Taken { since: Instant::now(), shown, had: false, pressed: false, over: None });
                continue;
            }
            None => {}
            Some(t) if wanted => {
                let front = unsafe { GetForegroundWindow() };
                t.over = None;
                if !t.had && !t.pressed && t.since.elapsed() > TRIES / 2 {
                    t.pressed = true;
                    super::app::to_front(w);
                }
                if front == w || !t.had && come(w) {
                    if !std::mem::replace(&mut t.had, true) {
                        // Coming in front it came over the panels too.
                        windows::raise();
                        let [x, y] = begins(windows::place(Which::Board), windows::place(Which::Report), spot::screen(&super::now()).area, t.shown);
                        unsafe { SetCursorPos(x, y) };
                    }
                } else if t.had && !front.is_null() || !t.had && t.since.elapsed() > TRIES {
                    // The player went on to something else, or it can't be had.
                    show::let_go();
                }
            }
            Some(t) => {
                let front = unsafe { GetForegroundWindow() };
                let front = front == w || front.is_null();
                // The application overlay comes in front by itself, in a moment.
                let waits = front && show::app_open() && t.over.get_or_insert_with(Instant::now).elapsed() < TRIES;
                if !waits {
                    if front {
                        keys::back_to_game();
                    }
                    unsafe { ShowWindow(w, SW_HIDE) };
                    taken = None;
                }
            }
        }
        // It is waited for: the mouse has to be there, and the game's again, at once.
        std::thread::sleep(Duration::from_millis(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::siege::windows::Panel;

    #[test]
    fn the_pointer_begins_on_the_panel() {
        let screen = [1920, 0, 3840, 1080];
        let (board, report) = (Some([2200, 200, 3600, 900]), Some([3400, 100, 3800, 700]));
        assert_eq!(begins(board, report, screen, None), [2900, 550]);
        assert_eq!(begins(None, report, screen, None), [3600, 136]);
        assert_eq!(begins(None, None, screen, None), [2880, 540]);
        // Half off the screen it is still on it.
        assert_eq!(begins(Some([3700, 1000, 4400, 1500]), None, screen, None), [3839, 1079]);
        // Where the player had it on the panel it stays, and beside it that is no use.
        assert_eq!(begins(board, report, screen, Some([2210, 890])), [2210, 890]);
        assert_eq!(begins(board, report, screen, Some([3700, 300])), [2900, 550]);
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const core::ffi::c_void, flags: u32, access: u32, security: *const core::ffi::c_void) -> isize;
        fn SetThreadDesktop(desktop: isize) -> BOOL;
        fn CloseDesktop(desktop: isize) -> BOOL;
    }

    /// On a desktop of its own, which nobody sees and no other window is on.
    #[test]
    fn it_lies_under_the_panels_and_catches_what_goes_beside_them() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::spawn(|| unsafe {
            let name: Vec<u16> = "padloom-test-hand\0".encode_utf16().collect();
            let desktop = CreateDesktopW(name.as_ptr(), std::ptr::null(), std::ptr::null(), 0, 0x1000_0000, std::ptr::null());
            if desktop == 0 || SetThreadDesktop(desktop) == 0 {
                eprintln!("no desktop of its own to try it on");
                return;
            }
            {
                let (w, mut panel) = (make().unwrap(), Panel::new(Which::Board).unwrap());
                let dots = vec![255u8; 200 * 100 * 4];
                panel.put([100, 100], [200, 100], &dots, 1.0, true);
                panel.let_through(false);
                let under = |x, y| WindowFromPoint(POINT { x, y });
                assert!(under(150, 150) != w && !under(150, 150).is_null());
                let board = under(150, 150);
                lay(w, [0, 0, 640, 480]);
                assert_eq!((under(150, 150), under(20, 20), under(400, 300)), (board, w, w));
                assert_eq!(windows::place(Which::Board), Some([100, 100, 300, 200]));
                // Over them, as it is when it has just come in front, it goes under them again.
                SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                assert_eq!(under(150, 150), w);
                windows::raise();
                panel.look();
                assert_eq!(under(150, 150), board);
                // The wheel goes to the panel under the pointer, and to none beside it.
                windows::wheel([150, 150], 120);
                windows::wheel([20, 20], 120);
                assert_eq!(panel.look().wheel, 120);
                // The scoreboard's key was pressed in the game and is let go of here.
                crate::kbm::hold_down(0xEC);
                assert!(crate::kbm::pressed(0xEC));
                SendMessageW(w, WM_KEYUP, 0xEC, 0);
                assert!(!crate::kbm::pressed(0xEC));
                crate::kbm::hold_down(0xEC);
                SendMessageW(board, WM_KEYUP, 0xEC, 0);
                assert!(!crate::kbm::pressed(0xEC));
                // Closed with its key it stays.
                SendMessageW(w, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
                SendMessageW(w, WM_CLOSE, 0, 0);
                assert!(IsWindow(w) != 0 && named(w as isize) && !named(board as isize));
                panel.hide();
                assert_eq!((under(150, 150), windows::place(Which::Board)), (w, None));
                DestroyWindow(w);
            }
            CloseDesktop(desktop);
        })
        .join()
        .unwrap();
    }
}
