//! Windows SendInput backend for the mapping `Sink`.

use crate::keys;
use crate::mapping::Sink;
use crate::model::{MacroStep, WheelDir};
use std::mem::size_of;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Tag in dwExtraInfo so injected events can be told apart from physical ones.
pub const INJECT_TAG: usize = 0x50AD_100D;
const WHEEL_DELTA_I: i32 = 120;

pub type MacroLib = std::sync::Arc<std::sync::Mutex<Vec<crate::model::MacroDef>>>;

#[derive(Default)]
pub struct WinSink {
    pub macros: MacroLib,
    /// The profile a rebind asked to change to, for the engine to see to.
    pub profile: Option<String>,
}

fn send(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

fn mouse_input(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: INJECT_TAG },
        },
    }
}

fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: INJECT_TAG } },
    }
}

/// Scan-code injection works with games that read raw scan codes; media keys and Pause need VK mode.
fn key_event(vk: u16, down: bool) -> INPUT {
    let up = if down { 0 } else { KEYEVENTF_KEYUP };
    let vk_mode = matches!(vk, 0x13 | 0xA6..=0xB7) || vk > 0xFF;
    if !vk_mode {
        let sc = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
        if sc != 0 {
            let prefix = (sc >> 8) & 0xFF;
            let ext = if prefix == 0xE0 || prefix == 0xE1 { KEYEVENTF_EXTENDEDKEY } else { 0 };
            return key_input(vk, (sc & 0xFF) as u16, KEYEVENTF_SCANCODE | ext | up);
        }
    }
    key_input(vk, 0, up)
}

fn mouse_button(vk: u16, down: bool) -> INPUT {
    let (flags, data) = match (vk, down) {
        (0x01, true) => (MOUSEEVENTF_LEFTDOWN, 0),
        (0x01, false) => (MOUSEEVENTF_LEFTUP, 0),
        (0x02, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
        (0x02, false) => (MOUSEEVENTF_RIGHTUP, 0),
        (0x04, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
        (0x04, false) => (MOUSEEVENTF_MIDDLEUP, 0),
        (0x05, true) => (MOUSEEVENTF_XDOWN, XBUTTON1 as i32),
        (0x05, false) => (MOUSEEVENTF_XUP, XBUTTON1 as i32),
        (_, true) => (MOUSEEVENTF_XDOWN, XBUTTON2 as i32),
        (_, false) => (MOUSEEVENTF_XUP, XBUTTON2 as i32),
    };
    mouse_input(0, 0, data, flags)
}

fn wheel_input(dir: WheelDir, notches: i32) -> INPUT {
    let n = notches.clamp(-64, 64) * WHEEL_DELTA_I;
    match dir {
        WheelDir::Up => mouse_input(0, 0, n, MOUSEEVENTF_WHEEL),
        WheelDir::Down => mouse_input(0, 0, -n, MOUSEEVENTF_WHEEL),
        WheelDir::Right => mouse_input(0, 0, n, MOUSEEVENTF_HWHEEL),
        WheelDir::Left => mouse_input(0, 0, -n, MOUSEEVENTF_HWHEEL),
    }
}

/// Presses and lets go of the key at a place on the keyboard, with Shift held round it if asked.
/// By place rather than by key, so it types what the layout of the window in front says.
pub fn tap_scan(scan: u16, extended: bool, shift: bool) {
    let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let at = |scan: u16, flags: u32| key_input(0, scan, KEYEVENTF_SCANCODE | flags);
    let mut v = Vec::with_capacity(4);
    if shift {
        v.push(at(0x2A, 0));
    }
    v.extend([at(scan, ext), at(scan, ext | KEYEVENTF_KEYUP)]);
    if shift {
        v.push(at(0x2A, KEYEVENTF_KEYUP));
    }
    send(&v);
}

/// Ctrl+V, with V at the place given.
pub fn paste(v: u16) {
    let at = |scan: u16, up: bool| key_input(0, scan, KEYEVENTF_SCANCODE | if up { KEYEVENTF_KEYUP } else { 0 });
    send(&[at(0x1D, false), at(v, false), at(v, true), at(0x1D, true)]);
}

pub fn type_text(text: &str) {
    let mut v = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        v.push(key_input(0, unit, KEYEVENTF_UNICODE));
        v.push(key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    }
    for chunk in v.chunks(64) {
        send(chunk);
    }
}

impl Sink for WinSink {
    fn key(&mut self, vk: u16, down: bool) {
        crate::health::key(vk, down);
        if keys::is_mouse(vk) {
            send(&[mouse_button(vk, down)]);
        } else {
            send(&[key_event(vk, down)]);
        }
    }

    fn wheel(&mut self, dir: WheelDir, notches: i32) {
        send(&[wheel_input(dir, notches)]);
    }

    fn mouse_move(&mut self, dx: i32, dy: i32) {
        send(&[mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE)]);
    }

    fn mouse_abs(&mut self, dx: f32, dy: f32) {
        unsafe {
            let cx = GetSystemMetrics(SM_CXSCREEN) as f32 / 2.0;
            let cy = GetSystemMetrics(SM_CYSCREEN) as f32 / 2.0;
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
            let vw = (GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32 - 1.0).max(1.0);
            let vh = (GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32 - 1.0).max(1.0);
            if !dx.is_finite() || !dy.is_finite() {
                return;
            }
            let nx = (((cx + dx) - vx) / vw * 65535.0).clamp(0.0, 65535.0) as i32;
            let ny = (((cy + dy) - vy) / vh * 65535.0).clamp(0.0, 65535.0) as i32;
            send(&[mouse_input(nx, ny, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)]);
        }
    }

    fn text(&mut self, text: &str) {
        type_text(text);
    }

    fn run(&mut self, command: &str) {
        use std::os::windows::process::CommandExt;
        let command = command.trim();
        if command.is_empty() {
            return;
        }
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd")
            .raw_arg(format!("/C start \"\" {command}"))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }

    fn load_profile(&mut self, name: &str) {
        self.profile = Some(name.to_string());
    }

    fn keyboard(&mut self) {
        crate::osk::toggle();
    }

    fn run_macro(&mut self, steps: &[MacroStep]) {
        let m = crate::model::MacroDef { name: String::new(), steps: steps.iter().take(1000).cloned().collect(), repeat: 1, hotkey: None };
        start(m, None);
    }

    fn run_macro_ref(&mut self, name: &str) {
        let found = self.macros.lock().ok().and_then(|lib| lib.iter().find(|m| m.name == name).cloned());
        if let Some(m) = found {
            trigger(m);
        }
    }

    fn release_macro_ref(&mut self, name: &str) {
        release(name);
    }
}

// ---------------------------------------------------------------------------------------------
// Macro runs: every playing macro is registered so it can be cancelled, and every run releases
// the keys and mouse buttons it still holds when it ends, however it ends.

/// Most passes any one repeated section makes in a run (0 = no limit). Set from Settings.
static MAX_PASSES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(10_000);
/// Longest a single run may last, in seconds (0 = no limit). Set from Settings.
static MAX_SECS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(600);

pub fn set_limits(max_passes: u32, max_secs: u32) {
    MAX_PASSES.store(max_passes, std::sync::atomic::Ordering::Relaxed);
    MAX_SECS.store(max_secs, std::sync::atomic::Ordering::Relaxed);
}

fn pass_limit() -> u32 {
    match MAX_PASSES.load(std::sync::atomic::Ordering::Relaxed) {
        0 => u32::MAX,
        n => n,
    }
}

/// Cancellation and hold state shared between a run and whoever started it.
#[derive(Clone)]
pub struct Control {
    cancel: Arc<std::sync::atomic::AtomicBool>,
    held: Arc<std::sync::atomic::AtomicBool>,
    started: std::time::Instant,
}

impl Control {
    pub fn new(held: bool) -> Self {
        Self { cancel: Arc::default(), held: Arc::new(std::sync::atomic::AtomicBool::new(held)), started: std::time::Instant::now() }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn release(&self) {
        self.held.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn held(&self) -> bool {
        self.held.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn stopped(&self) -> bool {
        let secs = MAX_SECS.load(std::sync::atomic::Ordering::Relaxed);
        self.cancel.load(std::sync::atomic::Ordering::Relaxed) || (secs > 0 && self.started.elapsed().as_secs() >= secs as u64)
    }
    /// Sleeps in short slices so a cancel takes effect within a few milliseconds.
    pub fn sleep(&self, ms: u64) {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while !self.stopped() {
            let now = std::time::Instant::now();
            if now >= end {
                break;
            }
            std::thread::sleep((end - now).min(std::time::Duration::from_millis(5)));
        }
    }
}

struct Run {
    id: u64,
    ctl: Control,
}

fn runs() -> &'static Mutex<std::collections::HashMap<String, Run>> {
    static RUNS: std::sync::OnceLock<Mutex<std::collections::HashMap<String, Run>>> = std::sync::OnceLock::new();
    RUNS.get_or_init(Default::default)
}

static NEXT_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Press of a saved macro's trigger: starts it, or stops it if it is already playing.
pub fn trigger(m: crate::model::MacroDef) {
    let name = m.name.clone();
    if let Ok(map) = runs().lock() {
        if let Some(r) = map.get(&name) {
            r.ctl.cancel();
            return;
        }
    }
    start(m, Some(name));
}

/// Starts a run. Named runs are keyed by macro name (one at a time); unnamed ones get a unique key.
fn start(m: crate::model::MacroDef, name: Option<String>) {
    let id = NEXT_RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let key = name.unwrap_or_else(|| format!("\u{0}inline-{id}"));
    let ctl = Control::new(true);
    if let Ok(mut map) = runs().lock() {
        map.insert(key.clone(), Run { id, ctl: ctl.clone() });
    }
    std::thread::spawn(move || {
        play_def_with(&m, &ctl);
        if let Ok(mut map) = runs().lock() {
            if map.get(&key).is_some_and(|r| r.id == id) {
                map.remove(&key);
            }
        }
    });
}

/// Release of a saved macro's trigger: ends its hold-to-repeat sections after the current pass.
pub fn release(name: &str) {
    if let Ok(map) = runs().lock() {
        if let Some(r) = map.get(name) {
            r.ctl.release();
        }
    }
}

pub fn running() -> usize {
    runs().lock().map(|m| m.len()).unwrap_or(0)
}

/// Stops every playing macro.
pub fn cancel_all() {
    if let Ok(map) = runs().lock() {
        for r in map.values() {
            r.ctl.cancel();
        }
    }
}

/// Stops every playing macro and waits (bounded) until they have released their inputs.
pub fn cancel_all_and_wait(timeout: std::time::Duration) {
    cancel_all();
    let end = std::time::Instant::now() + timeout;
    while running() > 0 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Plays a library macro `repeat` times on this thread (no cancellation). Used by Test.
pub fn play_def(m: &crate::model::MacroDef) {
    play_def_with(m, &Control::new(false));
}

pub fn play_def_with(m: &crate::model::MacroDef, ctl: &Control) {
    let steps: Vec<MacroStep> = m.steps.iter().take(1000).cloned().collect();
    for _ in 0..m.repeat.clamp(1, 100) {
        if ctl.stopped() {
            break;
        }
        run_steps(&steps, &mut WinSink::default(), ctl);
    }
}

/// Runs steps with repeat sections. Whatever this run still holds is released on the way out.
pub fn run_steps<S: Sink>(steps: &[MacroStep], sink: &mut S, ctl: &Control) {
    let mut down: Vec<u16> = Vec::new();
    // Open repeat sections: (index of the RepeatStart, times, passes finished).
    let mut open: Vec<(usize, u32, u32)> = Vec::new();
    let mut pc = 0;
    loop {
        if ctl.stopped() {
            break;
        }
        // A section left open runs to the end of the macro.
        let step = match steps.get(pc) {
            Some(s) => s.clone(),
            None if !open.is_empty() => MacroStep::RepeatEnd,
            None => break,
        };
        match &step {
            MacroStep::Tap { vk } => {
                sink.key(*vk, true);
                ctl.sleep(15);
                sink.key(*vk, false);
            }
            MacroStep::Down { vk } => {
                sink.key(*vk, true);
                if !down.contains(vk) {
                    down.push(*vk);
                }
            }
            MacroStep::Up { vk } => {
                sink.key(*vk, false);
                down.retain(|v| v != vk);
            }
            MacroStep::Wheel { dir, notches } => sink.wheel(*dir, (*notches).min(64) as i32),
            MacroStep::Move { dx, dy } => sink.mouse_move(*dx, *dy),
            MacroStep::Wait { ms } => ctl.sleep((*ms).min(60_000) as u64),
            MacroStep::Text { text } => sink.text(text),
            MacroStep::Note { .. } => {}
            MacroStep::RepeatStart { times } => open.push((pc, *times, 0)),
            MacroStep::RepeatEnd => {
                if let Some((start, times, passes)) = open.last_mut() {
                    *passes += 1;
                    let again = match *times {
                        0 => ctl.held(),
                        crate::model::REPEAT_UNTIL_STOPPED => true,
                        n => *passes < n,
                    };
                    if again && *passes < pass_limit() {
                        pc = *start + 1;
                        continue;
                    }
                    open.pop();
                }
                if pc >= steps.len() {
                    // Implicit end of a section left open; nothing more to run.
                    if open.is_empty() {
                        break;
                    }
                    continue;
                }
            }
        }
        pc += 1;
    }
    for vk in down.into_iter().rev() {
        sink.key(vk, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MacroStep as S, REPEAT_UNTIL_STOPPED, WheelDir};

    /// Records key events; optionally cancels the run after N key-downs.
    #[derive(Default)]
    struct Rec {
        events: Vec<(u16, bool)>,
        cancel_after: Option<(usize, Control)>,
    }
    impl Sink for Rec {
        fn key(&mut self, vk: u16, down: bool) {
            self.events.push((vk, down));
            if let Some((n, ctl)) = &self.cancel_after {
                if self.events.iter().filter(|e| e.1).count() >= *n {
                    ctl.cancel();
                }
            }
        }
        fn wheel(&mut self, _: WheelDir, _: i32) {}
        fn mouse_move(&mut self, _: i32, _: i32) {}
        fn mouse_abs(&mut self, _: f32, _: f32) {}
        fn text(&mut self, _: &str) {}
        fn run(&mut self, _: &str) {}
        fn run_macro(&mut self, _: &[MacroStep]) {}
        fn run_macro_ref(&mut self, _: &str) {}
    }

    fn taps(r: &Rec, vk: u16) -> usize {
        r.events.iter().filter(|e| **e == (vk, true)).count()
    }

    #[test]
    fn repeats_only_the_section() {
        let steps = [S::Tap { vk: 1 }, S::RepeatStart { times: 3 }, S::Tap { vk: 2 }, S::RepeatEnd, S::Tap { vk: 3 }];
        let mut r = Rec::default();
        run_steps(&steps, &mut r, &Control::new(false));
        assert_eq!((taps(&r, 1), taps(&r, 2), taps(&r, 3)), (1, 3, 1));
    }

    #[test]
    fn nested_sections_multiply() {
        let steps = [S::RepeatStart { times: 2 }, S::Tap { vk: 1 }, S::RepeatStart { times: 3 }, S::Tap { vk: 2 }, S::RepeatEnd, S::RepeatEnd];
        let mut r = Rec::default();
        run_steps(&steps, &mut r, &Control::new(false));
        assert_eq!((taps(&r, 1), taps(&r, 2)), (2, 6));
    }

    #[test]
    fn open_section_runs_to_the_end() {
        let steps = [S::Tap { vk: 1 }, S::RepeatStart { times: 4 }, S::Tap { vk: 2 }];
        let mut r = Rec::default();
        run_steps(&steps, &mut r, &Control::new(false));
        assert_eq!((taps(&r, 1), taps(&r, 2)), (1, 4));
    }

    #[test]
    fn while_held_runs_once_when_not_held_and_stray_end_is_ignored() {
        let steps = [S::RepeatEnd, S::RepeatStart { times: 0 }, S::Tap { vk: 2 }, S::RepeatEnd];
        let mut r = Rec::default();
        run_steps(&steps, &mut r, &Control::new(false));
        assert_eq!(taps(&r, 2), 1);
    }

    #[test]
    fn cancel_releases_held_keys() {
        let ctl = Control::new(true);
        let steps = [S::Down { vk: 7 }, S::Down { vk: 8 }, S::RepeatStart { times: REPEAT_UNTIL_STOPPED }, S::Tap { vk: 2 }, S::RepeatEnd];
        let mut r = Rec { cancel_after: Some((10, ctl.clone())), ..Default::default() };
        run_steps(&steps, &mut r, &ctl);
        assert!(r.events.contains(&(7, false)) && r.events.contains(&(8, false)), "held keys released on cancel");
        let downs = r.events.iter().filter(|e| e.1).count();
        let ups = r.events.iter().filter(|e| !e.1).count();
        assert_eq!(downs, ups, "every press has a release");
    }

    #[test]
    fn pass_limit_and_no_limit() {
        let steps = [S::RepeatStart { times: REPEAT_UNTIL_STOPPED }, S::Tap { vk: 2 }, S::RepeatEnd];
        set_limits(50, 0);
        let mut r = Rec::default();
        run_steps(&steps, &mut r, &Control::new(false));
        assert_eq!(taps(&r, 2), 50);
        // No limit: only a cancel ends it.
        set_limits(0, 0);
        let ctl = Control::new(true);
        let mut r = Rec { cancel_after: Some((300, ctl.clone())), ..Default::default() };
        run_steps(&steps, &mut r, &ctl);
        assert_eq!(taps(&r, 2), 300);
        set_limits(10_000, 600);
    }
}
