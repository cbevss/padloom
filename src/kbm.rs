//! Keyboard and mouse rebinding. Low-level hooks see every key and mouse button before apps do:
//! bound ones are swallowed and handed to the mapping engine (so they get the same actions, turbo,
//! toggle and hold as controller buttons); everything else passes straight through. Padloom's own
//! injected input is never touched, and nothing is swallowed while Padloom's window is in front.

use crate::output::INJECT_TAG;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const N: usize = 256;
static PRESSED: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
static BOUND: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
/// Swallow bound keys (mapping on and Padloom not in front).
static ACTIVE: AtomicBool = AtomicBool::new(false);
static START: Once = Once::new();

/// Is this key or mouse button physically held right now (as the hook last saw it)?
pub fn pressed(vk: u16) -> bool {
    PRESSED.get(vk as usize).is_some_and(|a| a.load(Ordering::Relaxed))
}

/// Set by the engine when the game in front runs as administrator and Padloom doesn't.
pub static GAME_ADMIN: AtomicBool = AtomicBool::new(false);

/// Starts watching keys and mouse buttons without hiding any (for the overlay).
pub fn observe() {
    START.call_once(|| {
        std::thread::Builder::new().name("padloom-kbm".into()).spawn(run_hooks).ok();
    });
}

/// Tells the hooks which keys to swallow. Starts the hooks the first time anything is bound.
pub fn set_bound(keys: impl Iterator<Item = u16>, active: bool) {
    let mut want = [false; N];
    let mut any = false;
    for k in keys {
        if let Some(w) = want.get_mut(k as usize) {
            *w = true;
            any = true;
        }
    }
    for (i, w) in want.iter().enumerate() {
        BOUND[i].store(*w, Ordering::Relaxed);
    }
    ACTIVE.store(active && any, Ordering::Relaxed);
    if any {
        START.call_once(|| {
            std::thread::Builder::new().name("padloom-kbm".into()).spawn(run_hooks).ok();
        });
    }
}

/// Records the key and says whether to hide it from other apps. Nothing is hidden while Padloom is in
/// front (ACTIVE is off then), so a rebound mouse button can never lock you out of Padloom.
fn swallow(vk: usize, down: bool) -> bool {
    PRESSED[vk].store(down, Ordering::Relaxed);
    ACTIVE.load(Ordering::Relaxed) && BOUND[vk].load(Ordering::Relaxed)
}

unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != INJECT_TAG {
                let down = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if swallow((k.vkCode & 0xFF) as usize, down) {
                    return 1;
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let m = &*(l as *const MSLLHOOKSTRUCT);
            if m.dwExtraInfo != INJECT_TAG {
                let x = if (m.mouseData >> 16) & 0xFFFF == 1 { 0x05 } else { 0x06 };
                let hit = match w as u32 {
                    WM_LBUTTONDOWN => Some((0x01, true)),
                    WM_LBUTTONUP => Some((0x01, false)),
                    WM_RBUTTONDOWN => Some((0x02, true)),
                    WM_RBUTTONUP => Some((0x02, false)),
                    WM_MBUTTONDOWN => Some((0x04, true)),
                    WM_MBUTTONUP => Some((0x04, false)),
                    WM_XBUTTONDOWN => Some((x, true)),
                    WM_XBUTTONUP => Some((x, false)),
                    _ => None,
                };
                if let Some((vk, down)) = hit {
                    if swallow(vk, down) {
                        return 1;
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }
}

fn run_hooks() {
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
        // Under game load a slow hook thread gets its hooks silently removed by Windows, which is what
        // made rebinds and turbo stop mid-match. Run at top priority and re-hook every few seconds.
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let me = GetModuleHandleW(std::ptr::null());
        let mut kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), me, 0);
        let mut ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), me, 0);
        SetTimer(std::ptr::null_mut(), 0, 2000, None);
        // Low-level hooks are called on this thread, so it has to keep pumping messages.
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                UnhookWindowsHookEx(kb);
                UnhookWindowsHookEx(ms);
                kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), me, 0);
                ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), me, 0);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(kb);
        UnhookWindowsHookEx(ms);
    }
}
