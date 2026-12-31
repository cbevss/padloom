//! Keyboard and mouse rebinding. Low-level hooks see every key and mouse button before apps do:
//! bound ones are swallowed and handed to the mapping engine (so they get the same actions, turbo,
//! toggle and hold as controller buttons); everything else passes straight through. Padloom's own
//! injected input is never touched, and nothing is swallowed while Padloom's window is in front.

use crate::output::INJECT_TAG;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Once, OnceLock};
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const N: usize = 256;
static PRESSED: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
static BOUND: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
/// Swallow bound keys (mapping on and Padloom not in front).
static ACTIVE: AtomicBool = AtomicBool::new(false);
static START: Once = Once::new();

/// Not real keys: the wheel being scrolled up or down. `pressed` is true for a moment after each notch.
pub const WHEEL_UP: u16 = 0x100;
pub const WHEEL_DOWN: u16 = 0x101;
/// How long a wheel notch stays lit.
const WHEEL_MS: u64 = 160;
/// When the wheel last moved up and down, in ms on `clock` (0 = never).
static WHEEL: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

// One writer (the existing keyboard/mouse hook thread), independent script readers.
// Each entry carries its sequence number so wraparound cannot replay stale data.
const SLOT_CAP: usize = 256;
static SLOT_LOG: [AtomicU64; SLOT_CAP] = [const { AtomicU64::new(0) }; SLOT_CAP];
static SLOT_END: AtomicU64 = AtomicU64::new(0);
static SLOT_USERS: AtomicU64 = AtomicU64::new(0);
static SLOT_PART: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
fn slot_push(value: u64) {
    let n = SLOT_END.load(Ordering::Relaxed);
    SLOT_LOG[n as usize % SLOT_CAP].store((n << 2) | value, Ordering::Release);
    SLOT_END.store(n + 1, Ordering::Release);
}
fn slot_input(value: u64, delta: i32) {
    if SLOT_USERS.load(Ordering::Acquire) == 0 || !crate::scripts::allowed() {
        SLOT_PART.store(0, Ordering::Relaxed);
        return;
    }
    if value != 0 {
        SLOT_PART.store(0, Ordering::Relaxed);
        slot_push(value);
    } else {
        let total = SLOT_PART.load(Ordering::Relaxed) + delta;
        SLOT_PART.store(total % 120, Ordering::Relaxed);
        for _ in 0..(total / 120).abs() { slot_push(0); }
    }
}
pub struct SlotReader(u64);
impl SlotReader {
    pub fn new() -> Self {
        observe();
        if SLOT_USERS.fetch_add(1, Ordering::AcqRel) == 0 {
            SLOT_PART.store(0, Ordering::Relaxed);
        }
        Self(SLOT_END.load(Ordering::Acquire))
    }
    pub fn read(&mut self) -> Option<i32> {
        let end = SLOT_END.load(Ordering::Acquire);
        if !crate::scripts::allowed() || self.0 == end {
            self.0 = end;
            return None;
        }
        let entry = SLOT_LOG[self.0 as usize % SLOT_CAP].load(Ordering::Acquire);
        if entry >> 2 != self.0 {
            self.0 = SLOT_END.load(Ordering::Acquire).saturating_sub(SLOT_CAP as u64);
            return Some(-1);
        }
        self.0 += 1;
        Some((entry & 3) as i32)
    }
}
impl Drop for SlotReader {
    fn drop(&mut self) { SLOT_USERS.fetch_sub(1, Ordering::AcqRel); }
}

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Is this key or mouse button physically held right now (as the hook last saw it)?
/// Shift, Ctrl and Alt (0x10 to 0x12) are held when either side is.
pub fn pressed(vk: u16) -> bool {
    let held = |vk: u16| PRESSED.get(vk as usize).is_some_and(|a| a.load(Ordering::Relaxed));
    match vk {
        WHEEL_UP | WHEEL_DOWN => {
            let at = WHEEL[(vk - WHEEL_UP) as usize].load(Ordering::Relaxed);
            at != 0 && clock().saturating_sub(at) < WHEEL_MS
        }
        0x10 => held(0x10) || held(0xA0) || held(0xA1),
        0x11 => held(0x11) || held(0xA2) || held(0xA3),
        0x12 => held(0x12) || held(0xA4) || held(0xA5),
        _ => held(vk),
    }
}

/// Is any key or mouse button held, or the wheel turning? Keys Padloom presses itself don't count.
pub fn any_pressed() -> bool {
    PRESSED.iter().any(|a| a.load(Ordering::Relaxed)) || pressed(WHEEL_UP) || pressed(WHEEL_DOWN)
}

/// Dev aid for `--snapshot ... --press`: shows these keys and mouse buttons as held.
pub fn show_pressed(keys: &[u16]) {
    for vk in keys {
        if matches!(*vk, WHEEL_UP | WHEEL_DOWN) {
            // A scroll that never stops.
            WHEEL[(*vk - WHEEL_UP) as usize].store(u64::MAX, Ordering::Relaxed);
        } else if let Some(a) = PRESSED.get(*vk as usize) {
            a.store(true, Ordering::Relaxed);
        }
    }
}

/// For tests: there is only one of what they change here.
#[cfg(test)]
pub static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// For tests: the hook saw this key go down.
#[cfg(test)]
pub fn hold_down(vk: u16) {
    PRESSED[vk as usize].store(true, Ordering::Relaxed);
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

/// The key that does something for Padloom at this moment, so that the game isn't to have it, and
/// the one that is being kept from it until it is let go of. None is 0.
static KEEP: AtomicU16 = AtomicU16::new(0);
static KEPT: AtomicU16 = AtomicU16::new(0);

pub fn keep(vk: u16) {
    KEEP.store(vk, Ordering::Relaxed);
}

/// Whether this key is held down and kept from the game. For `pressed` it isn't held.
pub fn kept(vk: u16) -> bool {
    vk != 0 && KEPT.load(Ordering::Relaxed) == vk
}

/// Whether the key is to be kept, all the way from being pressed to being let go of: the game
/// never gets one half of it.
fn keeps(vk: u16, down: bool) -> bool {
    if !down {
        return KEPT.compare_exchange(vk, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() && vk != 0;
    }
    if vk != 0 && KEEP.load(Ordering::Relaxed) == vk && !pressed(vk) {
        KEPT.store(vk, Ordering::Relaxed);
    }
    kept(vk)
}

/// Records the key and says whether to hide it from other apps. Nothing is hidden while Padloom is in
/// front (ACTIVE is off then), so a rebound mouse button can never lock you out of Padloom.
fn swallow(vk: usize, down: bool) -> bool {
    if keeps(vk as u16, down) {
        return true;
    }
    PRESSED[vk].store(down, Ordering::Relaxed);
    ACTIVE.load(Ordering::Relaxed) && BOUND[vk].load(Ordering::Relaxed)
}

/// Of the keys held down, those Windows has down as well: it knows nothing of one that was kept
/// from the other apps.
static KNOWN: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];

/// Catches up on what the hooks weren't told. Padloom also listens to the keyboards themselves,
/// to know which one is used, and from a program that does Windows keeps the keys of its hook
/// for as long as one of its windows is in front. A key let go of there would count as held
/// until it is pressed again: the scoreboard stayed up after its key.
///
/// The engine looks at every pass. `own` says that such a window is in front, or just was, `away`
/// that it is one the game's keys are of no use in, so that nothing kept from the game is still held.
pub fn catch_up(own: bool, away: bool, down: impl Fn(u16) -> bool) {
    for (vk, held) in PRESSED.iter().enumerate() {
        if !held.load(Ordering::Relaxed) {
            KNOWN[vk].store(false, Ordering::Relaxed);
        } else if down(vk as u16) {
            KNOWN[vk].store(true, Ordering::Relaxed);
        } else if own && (KNOWN[vk].swap(false, Ordering::Relaxed) || away && BOUND[vk].load(Ordering::Relaxed)) {
            held.store(false, Ordering::Relaxed);
        }
    }
    if away {
        KEPT.store(0, Ordering::Relaxed);
    }
}

/// The same from the windows over the game, which are told of a key or a button themselves when
/// it is let go of: also of one that was kept from the game, and at once.
pub fn told(msg: u32, w: WPARAM) {
    let vk = match msg {
        WM_KEYUP | WM_SYSKEYUP => (w & 0xFF) as u16,
        WM_MBUTTONUP => 0x04,
        WM_XBUTTONUP => if (w >> 16) & 0xFFFF == 1 { 0x05 } else { 0x06 },
        _ => return,
    };
    // Those with a left and a right one are told of without saying which it was.
    let sides: &[u16] = match vk {
        0x10 => &[0x10, 0xA0, 0xA1],
        0x11 => &[0x11, 0xA2, 0xA3],
        0x12 => &[0x12, 0xA4, 0xA5],
        _ => &[vk],
    };
    for vk in sides {
        PRESSED[*vk as usize].store(false, Ordering::Relaxed);
        let _ = KEPT.compare_exchange(*vk, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != INJECT_TAG {
                let down = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if down && matches!(k.vkCode, 0x31 | 0x32) && !pressed(k.vkCode as u16) {
                    slot_input((k.vkCode - 0x30) as u64, 0);
                }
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
                if w as u32 == WM_MOUSEWHEEL {
                    let notch = (m.mouseData >> 16) as u16 as i16;
                    if notch != 0 {
                        slot_input(0, i32::from(notch));
                        WHEEL[if notch > 0 { 0 } else { 1 }].store(clock(), Ordering::Relaxed);
                    }
                }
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
                // The new hooks go in before the old ones come out, so no key press or release
                // can slip through the gap (which left keys unlit or stuck in the overlay).
                let (old_kb, old_ms) = (kb, ms);
                kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), me, 0);
                ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), me, 0);
                UnhookWindowsHookEx(old_kb);
                UnhookWindowsHookEx(old_ms);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(kb);
        UnhookWindowsHookEx(ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With keys no keyboard has.
    #[test]
    fn a_key_is_kept_from_the_game_whole_or_not_at_all() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (one, other) = (0xE8usize, 0xE9usize);
        // Pressed before it was for Padloom, it is the game's until it is let go of.
        assert!(!swallow(one, true));
        keep(one as u16);
        assert!(!swallow(one, true) && !kept(one as u16) && !swallow(one, false));
        // Pressed now, the game hears nothing of it, and neither do rebinds and scripts.
        assert!(swallow(one, true) && swallow(one, true));
        assert!(kept(one as u16) && !pressed(one as u16) && !kept(0));
        assert!(!swallow(other, true) && !swallow(other, false));
        // It isn't Padloom's any more, but it is still down.
        keep(0);
        assert!(swallow(one, true) && swallow(one, false) && !kept(one as u16));
        assert!(!swallow(one, true) && !swallow(one, false));
    }

    #[test]
    fn a_key_let_go_of_unheard_is_no_longer_held() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (key, bound) = (0xEAusize, 0xEBusize);
        let held = || [pressed(key as u16), pressed(bound as u16)];
        let windows = |down: bool| move |vk: u16| down && vk == key as u16;
        BOUND[bound].store(true, Ordering::Relaxed);
        swallow(key, true);
        swallow(bound, true);
        // Windows is a moment behind the hook, and knows nothing of a key kept from the game.
        catch_up(true, false, windows(false));
        assert_eq!(held(), [true, true]);
        catch_up(false, false, windows(true));
        // The game is in front, where the hook hears everything itself.
        catch_up(false, false, windows(false));
        assert_eq!(held(), [true, true]);
        // One of Padloom's windows is: only Windows says that it was let go of.
        catch_up(true, false, windows(false));
        assert_eq!(held(), [false, true]);
        // Over the game the window itself is told of the other; the overlay forgets it.
        told(WM_KEYDOWN, bound);
        assert_eq!(held(), [false, true]);
        told(WM_KEYUP, bound);
        assert_eq!(held(), [false, false]);
        swallow(bound, true);
        catch_up(true, true, windows(false));
        assert_eq!(held(), [false, false]);
        BOUND[bound].store(false, Ordering::Relaxed);
        // The button that asked for the mouse was kept from the game, and Shift has two sides.
        KEPT.store(0x04, Ordering::Relaxed);
        told(WM_XBUTTONUP, 2 << 16);
        assert!(kept(0x04));
        told(WM_MBUTTONUP, 0);
        assert!(!kept(0x04));
        PRESSED[0xA1].store(true, Ordering::Relaxed);
        told(WM_KEYUP, 0x10);
        assert!(!pressed(0x10));
    }
}
