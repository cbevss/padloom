//! The windows the report and the scoreboard are drawn in: on top of everything, clear where
//! nothing is drawn, never with the keyboard, and with the mouse only when it is let through.

use super::cfg::Which;
use crate::toast::{put_picture, put_picture_in};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_LBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Wakes the thread of a panel the moment there is something for it to do. Looked for every so
/// often instead, a key or the mouse always waited for the next look.
pub struct Bell(OnceLock<isize>);

/// The scoreboard's.
pub static BOARD: Bell = Bell(OnceLock::new());

impl Bell {
    pub fn ring(&self) {
        if let Some(event) = self.0.get().filter(|e| **e != 0) {
            unsafe { SetEvent(*event as HANDLE) };
        }
    }

    /// Waits until it is rung or the mouse does something on a window of this thread, but no
    /// longer than that. Says whether there was anything.
    pub fn wait(&self, long: Duration) -> bool {
        let event = *self.0.get_or_init(|| unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as isize);
        if event == 0 {
            std::thread::sleep(long);
            return false;
        }
        // Only what came since the window was looked after: what nobody takes doesn't keep it up.
        unsafe { MsgWaitForMultipleObjectsEx(1, &(event as HANDLE), long.as_millis().clamp(1, 60_000) as u32, QS_ALLINPUT, 0) != WAIT_TIMEOUT }
    }
}

/// What the mouse did since the last look: where it is on the window, where it pressed, whether
/// it let go, and how far the wheel went.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Mouse {
    pub at: Option<(i32, i32)>,
    pub pressed: Option<(i32, i32)>,
    pub held: bool,
    pub wheel: i32,
}

/// One for each of the panels, one nobody looks at for the notes, which take no mouse, and those
/// of the editor's five windows.
static MICE: [Mutex<Mouse>; 10] = [const { Mutex::new(Mouse { at: None, pressed: None, held: false, wheel: 0 }) }; 10];
static OURS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_ours(window: isize) -> bool {
    lock(&OURS).contains(&window)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = ((l & 0xFFFF) as i16 as i32, (l >> 16 & 0xFFFF) as i16 as i32);
    // The button that asked for the mouse is let go of over the panel it was asked for.
    crate::kbm::told(msg, w);
    unsafe {
        let mouse = || lock(&MICE[(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as usize).min(9)]);
        match msg {
            // The game stays in front, whatever is pressed here.
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_MOUSEMOVE => {
                mouse().at = Some(at);
                let mut leave = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut leave);
                return 0;
            }
            WM_MOUSELEAVE => {
                let mut m = mouse();
                if !m.held {
                    m.at = None;
                }
                return 0;
            }
            WM_LBUTTONDOWN => {
                {
                    let mut m = mouse();
                    (m.pressed, m.held) = (Some(at), true);
                }
                SetCapture(hwnd);
                return 0;
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                mouse().held = false;
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                }
                return 0;
            }
            WM_MOUSEWHEEL => {
                mouse().wheel += (w >> 16 & 0xFFFF) as i16 as i32;
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

/// One of the windows. It belongs to the thread that made it.
pub struct Panel {
    hwnd: HWND,
    which: usize,
    through: bool,
    placed: Option<[i32; 3]>,
}

impl Panel {
    pub fn new(which: Which) -> Option<Self> {
        let name = match which {
            Which::Report => "PadloomReport\0",
            Which::Board => "PadloomBoard\0",
            Which::App => "PadloomGuides\0",
        };
        Self::named(name, which as usize)
    }

    /// One that is only looked at.
    pub fn plain() -> Option<Self> {
        Self::named("PadloomSiegeNotes\0", 3)
    }

    /// The one the defuser's warning is on, which may be up beside a notification.
    pub fn warning() -> Option<Self> {
        Self::named("PadloomDefuser\0", 9)
    }

    /// One of the five the panels are arranged with.
    pub fn arranging(n: usize) -> Option<Self> {
        Self::named("PadloomArrange\0", 4 + n.min(4))
    }

    fn named(name: &str, which: usize) -> Option<Self> {
        let class: Vec<u16> = name.encode_utf16().collect();
        let hwnd = unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW), ..std::mem::zeroed() };
            RegisterClassW(&wc);
            CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null())
        };
        if hwnd.is_null() {
            return None;
        }
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, which as isize) };
        lock(&OURS).push(hwnd as isize);
        *lock(&MICE[which]) = Mouse::default();
        Some(Self { hwnd, which, through: true, placed: None })
    }

    /// Handles what came in for the window, and says what the mouse did.
    pub fn look(&mut self) -> Mouse {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, self.hwnd, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
        let mut m = lock(&MICE[self.which]);
        let now = *m;
        (m.pressed, m.wheel) = (None, 0);
        now
    }

    /// Lets the mouse through to the game, or stops it here.
    pub fn let_through(&mut self, through: bool) {
        if std::mem::replace(&mut self.through, through) == through {
            return;
        }
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if through { style | bit } else { style & !bit });
        }
        if through {
            let mut m = lock(&MICE[self.which]);
            *m = Mouse::default();
        }
    }

    /// Puts a picture up with its corner there; again only if it stands otherwise or `new`.
    pub fn put(&mut self, at: [i32; 2], size: [i32; 2], dots: &[u8], seen: f32, new: bool) {
        let to = [at[0], at[1], (seen.clamp(0.0, 1.0) * 255.0) as i32];
        if (new || self.placed != Some(to)) && put_picture(self.hwnd, POINT { x: to[0], y: to[1] }, size[0], size[1], dots, to[2] as u8) {
            self.placed = Some(to);
        }
    }

    /// Puts another picture up without coming over the windows that are over it.
    pub fn renew(&mut self, at: [i32; 2], size: [i32; 2], dots: &[u8]) {
        if put_picture_in(self.hwnd, POINT { x: at[0], y: at[1] }, size[0], size[1], dots, 255, false) {
            self.placed = Some([at[0], at[1], 255]);
        }
    }

    pub fn is_up(&self) -> bool {
        self.placed.is_some()
    }

    pub fn hide(&mut self) {
        if self.placed.take().is_some() {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            *lock(&MICE[self.which]) = Mouse::default();
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        lock(&OURS).retain(|w| *w != self.hwnd as isize);
        unsafe { DestroyWindow(self.hwnd) };
    }
}

/// The window of the report or of the scoreboard, while it is up.
fn shown(which: Which) -> Option<HWND> {
    lock(&OURS).iter().map(|w| *w as HWND).find(|w| unsafe { GetWindowLongPtrW(*w, GWLP_USERDATA) == which as isize && IsWindowVisible(*w) != 0 })
}

/// Where that is, with the room its shadow takes.
pub fn place(which: Which) -> Option<[i32; 4]> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (unsafe { GetWindowRect(shown(which)?, &mut r) } != 0).then_some([r.left, r.top, r.right, r.bottom])
}

/// Puts the two over every other window.
pub fn raise() {
    for w in [Which::Report, Which::Board].into_iter().filter_map(shown) {
        unsafe { SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
}

/// The wheel was turned there: it is for the one of them that is under it.
pub fn wheel(at: [i32; 2], by: i32) {
    let under = unsafe { WindowFromPoint(POINT { x: at[0], y: at[1] }) };
    if let Some(which) = [Which::Report, Which::Board].into_iter().find(|w| shown(*w) == Some(under)) {
        lock(&MICE[which as usize]).wheel += by;
    }
}

/// Whether the mouse button that presses things is down: the right one, for whoever has them
/// changed over in Windows.
pub fn primary_down() -> bool {
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(button as i32) < 0
    }
}

/// Where the pointer is on the whole desk of screens.
pub fn pointer() -> [i32; 2] {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    [p.x, p.y]
}
