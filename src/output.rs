//! Windows SendInput backend for the mapping `Sink`.

use crate::keys;
use crate::mapping::Sink;
use crate::model::{MacroStep, WheelDir};
use std::mem::size_of;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Tag in dwExtraInfo so injected events can be told apart from physical ones.
pub const INJECT_TAG: usize = 0x50AD_100D;
const WHEEL_DELTA_I: i32 = 120;

pub type MacroLib = std::sync::Arc<std::sync::Mutex<Vec<crate::model::MacroDef>>>;

#[derive(Default)]
pub struct WinSink {
    pub macros: MacroLib,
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

fn type_text(text: &str) {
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

    fn run_macro(&mut self, steps: &[MacroStep]) {
        let steps: Vec<MacroStep> = steps.iter().take(1000).cloned().collect();
        std::thread::spawn(move || play_macro(&steps));
    }

    fn run_macro_ref(&mut self, name: &str) {
        let found = self.macros.lock().ok().and_then(|lib| lib.iter().find(|m| m.name == name).cloned());
        if let Some(m) = found {
            std::thread::spawn(move || play_def(&m));
        }
    }
}

/// Plays a library macro `repeat` times.
pub fn play_def(m: &crate::model::MacroDef) {
    let steps: Vec<MacroStep> = m.steps.iter().take(1000).cloned().collect();
    for _ in 0..m.repeat.clamp(1, 100) {
        play_macro(&steps);
    }
}

pub fn play_macro(steps: &[MacroStep]) {
    let mut sink = WinSink::default();
    let mut down: Vec<u16> = Vec::new();
    for step in steps {
        match step {
            MacroStep::Tap { vk } => {
                sink.key(*vk, true);
                std::thread::sleep(std::time::Duration::from_millis(15));
                sink.key(*vk, false);
            }
            MacroStep::Down { vk } => {
                sink.key(*vk, true);
                down.push(*vk);
            }
            MacroStep::Up { vk } => {
                sink.key(*vk, false);
                down.retain(|v| v != vk);
            }
            MacroStep::Wheel { dir, notches } => sink.wheel(*dir, (*notches).min(64) as i32),
            MacroStep::Move { dx, dy } => sink.mouse_move(*dx, *dy),
            MacroStep::Wait { ms } => std::thread::sleep(std::time::Duration::from_millis((*ms).min(60_000) as u64)),
            MacroStep::Text { text } => sink.text(text),
        }
    }
    for vk in down {
        sink.key(vk, false);
    }
}
