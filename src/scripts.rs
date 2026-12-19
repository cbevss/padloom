//! Lua scripts in the style Logitech G Hub uses: the script defines `OnEvent(event, arg, family)`
//! and calls functions like `MoveMouseRelative`, `PressKey` and `Sleep`. Pasted G Hub scripts run
//! as they are. Padloom adds controller events and a few controller functions on top.
//! A script runs from Run until Stop; stopping releases anything it was holding.
//! The engine is Luau (a superset of the Lua 5.1 that G Hub scripts are written in), shared with
//! the Emulation page.

use crate::mapping::{PadSnapshot, Sink};
use crate::model::{Btn, WheelDir};
use crate::output::WinSink;
use mlua::{Lua, MultiValue, Value, Variadic};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct ScriptDef {
    pub name: String,
    pub code: String,
    /// Key or mouse button that starts the script, and stops it when it is running.
    pub toggle_key: Option<u16>,
    /// Controller button that does the same.
    pub toggle_pad: Option<Btn>,
}

/// Latest controller state, written by the engine each tick.
static PAD: Mutex<Option<PadSnapshot>> = Mutex::new(None);
/// Off while rebinding is paused (mapping off, or "only in games" and no game in front).
static ALLOWED: AtomicBool = AtomicBool::new(true);
static RUNNING: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);
static LOGS: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);
/// Which controller the pad state comes from: "Xbox", "DualSense", "DualSense Edge", "DualShock 4"
/// or "Switch". Empty with none connected.
static PAD_KIND: Mutex<&'static str> = Mutex::new("");
/// The saved scripts, for their start/stop buttons. Read from disk the first time it is needed.
static LIBRARY: Mutex<Option<Vec<ScriptDef>>> = Mutex::new(None);
/// Whether each start/stop button was down on the last look, by script name.
static TOGGLE_WAS: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// Tells the start/stop buttons about a changed script list (the Scripts page calls it on every edit).
pub fn set_library(list: &[ScriptDef]) {
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = Some(list.to_vec());
}

/// Starts or stops scripts whose start/stop button has just been pressed. Called every engine
/// tick. With `quiet` (Padloom itself in front) presses are only noted, so choosing the button
/// doesn't run the script.
pub fn poll_toggles(quiet: bool) {
    let list = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(crate::storage::load_scripts).clone();
    let pad = pad_snapshot();
    let down = |vk: u16| if matches!(vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06) { crate::kbm::pressed(vk) || crate::platform::key_is_down(vk) } else { crate::platform::key_is_down(vk) };
    for def in toggled(&list, &|vk| down(vk), &|b| pad.is_some_and(|p| p.buttons[b.index()]), quiet) {
        if is_running(&def.name) { stop(&def.name) } else { start(&def) }
    }
}

/// The scripts whose start/stop button went from up to down since the last call.
fn toggled(list: &[ScriptDef], key: &dyn Fn(u16) -> bool, pad: &dyn Fn(Btn) -> bool, quiet: bool) -> Vec<ScriptDef> {
    let mut was = TOGGLE_WAS.lock().unwrap_or_else(|e| e.into_inner());
    let was = was.get_or_insert_with(HashMap::new);
    was.retain(|name, _| list.iter().any(|d| &d.name == name));
    let mut out = Vec::new();
    for def in list.iter().filter(|d| d.toggle_key.is_some() || d.toggle_pad.is_some()) {
        let now = def.toggle_key.is_some_and(key) || def.toggle_pad.is_some_and(pad);
        // The first look never fires, so a button already held when it is chosen does nothing.
        let before = was.insert(def.name.clone(), now).unwrap_or(now);
        if now && !before && !quiet {
            out.push(def.clone());
        }
    }
    out
}

pub fn set_pad(s: Option<PadSnapshot>, kind: &'static str) {
    *PAD.lock().unwrap_or_else(|e| e.into_inner()) = s;
    *PAD_KIND.lock().unwrap_or_else(|e| e.into_inner()) = if s.is_some() { kind } else { "" };
}

/// What scripts call the controller in use.
pub fn kind_name(kind: crate::model::ControllerKind, edge: bool) -> &'static str {
    use crate::model::ControllerKind::*;
    match kind {
        PlayStation if edge => "DualSense Edge",
        PlayStation => "DualSense",
        PlayStation4 => "DualShock 4",
        Nintendo => "Switch",
        Xbox => "Xbox",
    }
}

pub fn set_allowed(on: bool) {
    ALLOWED.store(on, Ordering::Relaxed);
}

pub(crate) fn allowed() -> bool {
    ALLOWED.load(Ordering::Relaxed)
}

pub fn is_running(name: &str) -> bool {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(name))
}

pub fn log(name: &str) -> Vec<String> {
    LOGS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(name).cloned()).unwrap_or_default()
}

pub(crate) fn pad_snapshot() -> Option<PadSnapshot> {
    *PAD.lock().unwrap_or_else(|e| e.into_inner())
}

fn push_log(name: &str, line: String) {
    let mut g = LOGS.lock().unwrap_or_else(|e| e.into_inner());
    let v = g.get_or_insert_with(HashMap::new).entry(name.to_string()).or_default();
    v.push(line);
    if v.len() > 200 {
        v.drain(..v.len() - 200);
    }
}

pub fn stop(name: &str) {
    if let Some(f) = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(name)) {
        f.store(true, Ordering::Relaxed);
    }
}

/// Starts a script on its own thread. It keeps running (answering events) until `stop`.
pub fn start(def: &ScriptDef) {
    stop(&def.name);
    let flag = Arc::new(AtomicBool::new(false));
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(def.name.clone(), flag.clone());
    if let Some(m) = LOGS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&def.name);
    }
    crate::kbm::observe();
    let def = def.clone();
    std::thread::Builder::new()
        .name("padloom-script".into())
        .spawn(move || {
            let held = Arc::new(Mutex::new(BTreeSet::new()));
            if let Err(e) = run(&def, flag.clone(), held.clone()) {
                if !flag.load(Ordering::Relaxed) {
                    push_log(&def.name, format!("Error: {e}"));
                }
            }
            // Let go of anything the script left pressed.
            let mut sink = WinSink::default();
            for vk in held.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                sink.key(*vk, false);
            }
            let mut g = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(m) = g.as_mut() {
                if m.get(&def.name).is_some_and(|f| Arc::ptr_eq(f, &flag)) {
                    m.remove(&def.name);
                }
            }
        })
        .ok();
}

/// G Hub mouse button numbers: 1 left, 2 right, 3 middle, 4 back, 5 forward.
fn mouse_vk(n: i64) -> Option<u16> {
    match n {
        1 => Some(0x01),
        2 => Some(0x02),
        3 => Some(0x04),
        4 => Some(0x05),
        5 => Some(0x06),
        _ => None,
    }
}

/// G Hub key names ("a", "lshift", "spacebar", "f1"...) or scan codes.
fn key_vk(v: &Value) -> Option<u16> {
    let number = match v {
        Value::Integer(n) => Some(*n as i64),
        Value::Number(n) if n.fract() == 0.0 => Some(*n as i64),
        _ => None,
    };
    if let Some(n) = number {
        let vk = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW(n as u32, 3) };
        return (vk != 0).then_some(vk as u16);
    }
    let s = v.as_string()?.to_str().ok()?.to_lowercase();
    let s = s.as_str();
    if s.len() == 1 {
        let c = s.as_bytes()[0];
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase() as u16);
        }
    }
    if let Some(n) = s.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(0x6F + n);
    }
    if let Some(n) = s.strip_prefix("num").and_then(|n| n.parse::<u16>().ok()).filter(|n| *n <= 9) {
        return Some(0x60 + n);
    }
    Some(match s {
        "escape" | "esc" => 0x1B,
        "tab" => 0x09,
        "capslock" => 0x14,
        "shift" | "lshift" => 0xA0,
        "rshift" => 0xA1,
        "ctrl" | "lctrl" => 0xA2,
        "rctrl" => 0xA3,
        "alt" | "lalt" => 0xA4,
        "ralt" => 0xA5,
        "lgui" | "win" | "lwin" => 0x5B,
        "rgui" | "rwin" => 0x5C,
        "spacebar" | "space" => 0x20,
        "enter" | "return" => 0x0D,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "minus" => 0xBD,
        "equal" => 0xBB,
        "lbracket" => 0xDB,
        "rbracket" => 0xDD,
        "backslash" => 0xDC,
        "semicolon" => 0xBA,
        "quote" => 0xDE,
        "tilde" => 0xC0,
        "comma" => 0xBC,
        "period" => 0xBE,
        "slash" => 0xBF,
        "printscreen" => 0x2C,
        "scrolllock" => 0x91,
        "pause" => 0x13,
        "numlock" => 0x90,
        _ => return None,
    })
}

/// Controller button names scripts can use: "A", "B", "LB", "DPadUp"...
fn btn_by_name(s: &str) -> Option<Btn> {
    let s = s.to_lowercase().replace([' ', '_', '-'], "");
    Some(match s.as_str() {
        "a" | "cross" => Btn::A,
        "b" | "circle" => Btn::B,
        "x" | "square" => Btn::X,
        "y" | "triangle" => Btn::Y,
        "lb" | "l1" => Btn::LB,
        "rb" | "r1" => Btn::RB,
        "back" | "view" | "select" | "share" | "create" => Btn::Back,
        "start" | "menu" | "options" => Btn::Start,
        "guide" | "home" | "ps" => Btn::Guide,
        "ls" | "l3" => Btn::LStick,
        "rs" | "r3" => Btn::RStick,
        "dpadup" | "up" => Btn::DUp,
        "dpaddown" | "down" => Btn::DDown,
        "dpadleft" | "left" => Btn::DLeft,
        "dpadright" | "right" => Btn::DRight,
        "touchpad" => Btn::Touchpad,
        // The DualSense mute button, the Xbox Share button, the Switch capture button.
        "misc" | "mute" | "capture" | "xboxshare" => Btn::Misc1,
        _ => return None,
    })
}

pub(crate) fn btn_name(b: Btn) -> &'static str {
    match b {
        Btn::A => "A",
        Btn::B => "B",
        Btn::X => "X",
        Btn::Y => "Y",
        Btn::LB => "LB",
        Btn::RB => "RB",
        Btn::Back => "Back",
        Btn::Start => "Start",
        Btn::Guide => "Guide",
        Btn::LStick => "LS",
        Btn::RStick => "RS",
        Btn::DUp => "DPadUp",
        Btn::DDown => "DPadDown",
        Btn::DLeft => "DPadLeft",
        Btn::DRight => "DPadRight",
        Btn::Touchpad => "Touchpad",
        Btn::Misc1 => "Misc",
    }
}

fn pad() -> PadSnapshot {
    PAD.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default()
}

/// What `stop` looks like from inside the script: an error that unwinds out of everything.
const STOPPED: &str = "padloom: script stopped";

fn run(def: &ScriptDef, stop: Arc<AtomicBool>, held: Arc<Mutex<BTreeSet<u16>>>) -> mlua::Result<()> {
    let lua = Lua::new();
    let t0 = Instant::now();
    // Busy loops without Sleep still stop.
    {
        let stop = stop.clone();
        lua.set_interrupt(move |_| {
            if stop.load(Ordering::Relaxed) { Err(mlua::Error::runtime(STOPPED)) } else { Ok(mlua::VmState::Continue) }
        });
    }
    let g = lua.globals();
    // Names from newer Lua that G Hub scripts may use and Luau spells differently.
    lua.load("load = load or loadstring\nmath.tointeger = math.tointeger or function(x) local n = tonumber(x) return n and n % 1 == 0 and n or nil end\nmath.type = math.type or function(x) return type(x) == 'number' and (x % 1 == 0 and 'integer' or 'float') or nil end").set_name("=padloom").exec()?;
    let primary = Arc::new(AtomicBool::new(false));
    let name = def.name.clone();

    let sink = Arc::new(Mutex::new(WinSink::default()));
    let press = {
        let (sink, held) = (sink.clone(), held.clone());
        move |vk: u16, down: bool| {
            if !allowed() && down {
                return;
            }
            let mut h = held.lock().unwrap_or_else(|e| e.into_inner());
            if down { h.insert(vk); } else if !h.remove(&vk) { return; }
            sink.lock().unwrap_or_else(|e| e.into_inner()).key(vk, down);
        }
    };

    {
        let stop = stop.clone();
        g.set("Sleep", lua.create_function(move |_, ms: Option<f64>| {
            let end = Instant::now() + Duration::from_micros((ms.unwrap_or(0.0).max(0.0) * 1000.0) as u64);
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Err(mlua::Error::runtime(STOPPED));
                }
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Ok(());
                }
                std::thread::sleep(left.min(Duration::from_millis(5)));
            }
        })?)?;
    }
    g.set("GetRunningTime", lua.create_function(move |_, ()| Ok(t0.elapsed().as_millis() as i64))?)?;
    {
        let name = name.clone();
        g.set("OutputLogMessage", lua.create_function(move |lua, args: MultiValue| {
            let fmt: mlua::Function = lua.globals().get::<mlua::Table>("string")?.get("format")?;
            let s: String = fmt.call(args)?;
            push_log(&name, s.trim_end_matches('\n').to_string());
            Ok(())
        })?)?;
    }
    g.set("ClearLog", lua.create_function({ let name = name.clone(); move |_, ()| {
        if let Some(m) = LOGS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { m.remove(&name); }
        Ok(())
    } })?)?;
    {
        let sink = sink.clone();
        g.set("MoveMouseRelative", lua.create_function(move |_, (x, y): (f64, f64)| {
            if allowed() { sink.lock().unwrap_or_else(|e| e.into_inner()).mouse_move(x.round() as i32, y.round() as i32); }
            Ok(())
        })?)?;
    }
    g.set("MoveMouseTo", lua.create_function(|_, (x, y): (f64, f64)| {
        // G Hub uses 0..65535 across the main screen.
        if allowed() {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN) as f64, GetSystemMetrics(SM_CYSCREEN) as f64) };
            unsafe { SetCursorPos((x / 65535.0 * w) as i32, (y / 65535.0 * h) as i32); }
        }
        Ok(())
    })?)?;
    g.set("GetMousePosition", lua.create_function(|_, ()| {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        let (w, h) = unsafe { GetCursorPos(&mut p); (GetSystemMetrics(SM_CXSCREEN).max(1) as f64, GetSystemMetrics(SM_CYSCREEN).max(1) as f64) };
        Ok(((p.x as f64 / w * 65535.0) as i64, (p.y as f64 / h * 65535.0) as i64))
    })?)?;
    {
        let sink = sink.clone();
        g.set("MoveMouseWheel", lua.create_function(move |_, n: i32| {
            if allowed() { sink.lock().unwrap_or_else(|e| e.into_inner()).wheel(WheelDir::Up, n); }
            Ok(())
        })?)?;
    }
    for (fname, down) in [("PressMouseButton", Some(true)), ("ReleaseMouseButton", Some(false)), ("PressAndReleaseMouseButton", None)] {
        let press = press.clone();
        g.set(fname, lua.create_function(move |_, n: i64| {
            if let Some(vk) = mouse_vk(n) {
                match down { Some(d) => press(vk, d), None => { press(vk, true); press(vk, false); } }
            }
            Ok(())
        })?)?;
    }
    for (fname, down) in [("PressKey", Some(true)), ("ReleaseKey", Some(false)), ("PressAndReleaseKey", None)] {
        let press = press.clone();
        g.set(fname, lua.create_function(move |_, keys: Variadic<Value>| {
            for k in keys.iter().filter_map(key_vk) {
                match down { Some(d) => press(k, d), None => { press(k, true); press(k, false); } }
            }
            Ok(())
        })?)?;
    }
    g.set("IsMouseButtonPressed", lua.create_function(|_, n: i64| Ok(mouse_vk(n).is_some_and(crate::kbm::pressed)))?)?;
    g.set("IsKeyPressed", lua.create_function(|_, k: Value| Ok(key_vk(&k).is_some_and(crate::platform::key_is_down)))?)?;
    g.set("IsModifierPressed", lua.create_function(|_, k: String| {
        let vks: &[u16] = match k.to_lowercase().as_str() {
            "shift" => &[0xA0, 0xA1], "lshift" => &[0xA0], "rshift" => &[0xA1],
            "ctrl" => &[0xA2, 0xA3], "lctrl" => &[0xA2], "rctrl" => &[0xA3],
            "alt" => &[0xA4, 0xA5], "lalt" => &[0xA4], "ralt" => &[0xA5],
            _ => &[],
        };
        Ok(vks.iter().any(|v| crate::platform::key_is_down(*v)))
    })?)?;
    g.set("IsKeyLockOn", lua.create_function(|_, k: String| {
        let vk = match k.to_lowercase().as_str() { "capslock" => 0x14, "numlock" => 0x90, "scrolllock" => 0x91, _ => return Ok(false) };
        Ok(unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) } & 1 != 0)
    })?)?;
    {
        let primary = primary.clone();
        g.set("EnablePrimaryMouseButtonEvents", lua.create_function(move |_, on: bool| { primary.store(on, Ordering::Relaxed); Ok(()) })?)?;
    }
    g.set("GetMKeyState", lua.create_function(|_, _: MultiValue| Ok(1))?)?;
    g.set("SetMKeyState", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    g.set("PlayMacro", lua.create_function(|_, name: String| {
        if allowed() { if let Some(m) = crate::storage::load_macros().into_iter().find(|m| m.name == name) { crate::output::trigger(m); } }
        Ok(())
    })?)?;
    g.set("AbortMacro", lua.create_function(|_, ()| { crate::output::cancel_all(); Ok(()) })?)?;
    // Padloom extras for controllers.
    g.set("IsControllerButtonPressed", lua.create_function(|_, b: String| Ok(btn_by_name(&b).is_some_and(|b| pad().buttons[b.index()])))?)?;
    g.set("IsControllerConnected", lua.create_function(|_, ()| Ok(pad_snapshot().is_some()))?)?;
    g.set("GetControllerType", lua.create_function(|_, ()| Ok(*PAD_KIND.lock().unwrap_or_else(|e| e.into_inner())))?)?;
    g.set("GetControllerAxis", lua.create_function(|_, a: String| {
        let p = pad();
        Ok(match a.to_lowercase().as_str() {
            "lx" => p.sticks[0][0], "ly" => p.sticks[0][1], "rx" => p.sticks[1][0], "ry" => p.sticks[1][1],
            "lt" | "l2" => p.triggers[0], "rt" | "r2" => p.triggers[1],
            _ => 0.0,
        })
    })?)?;

    lua.load(def.code.as_str()).set_name(def.name.as_str()).exec()?;
    let on_event: Option<mlua::Function> = g.get("OnEvent").ok();
    let Some(on_event) = on_event else {
        // A script without OnEvent just runs top to bottom once.
        return Ok(());
    };
    on_event.call::<()>(("PROFILE_ACTIVATED", 0, "kb"))?;

    let mut mouse_was = [false; 6];
    let mut pad_was = [false; crate::model::BTN_COUNT];
    let mut trig_was = [false; 2];
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let ok = allowed();
        for n in 1..=5i64 {
            let now = mouse_vk(n).is_some_and(crate::kbm::pressed) && ok;
            let i = n as usize;
            if now != mouse_was[i] {
                mouse_was[i] = now;
                if n == 1 && !primary.load(Ordering::Relaxed) {
                    continue;
                }
                on_event.call::<()>((if now { "MOUSE_BUTTON_PRESSED" } else { "MOUSE_BUTTON_RELEASED" }, n, "mouse"))?;
            }
        }
        let p = pad();
        for b in Btn::ALL {
            let now = p.buttons[b.index()] && ok;
            if now != pad_was[b.index()] {
                pad_was[b.index()] = now;
                on_event.call::<()>((if now { "CONTROLLER_BUTTON_PRESSED" } else { "CONTROLLER_BUTTON_RELEASED" }, btn_name(b), "controller"))?;
            }
        }
        for (i, name) in ["LT", "RT"].iter().enumerate() {
            let now = p.triggers[i] > 0.5 && ok;
            if now != trig_was[i] {
                trig_was[i] = now;
                on_event.call::<()>((if now { "CONTROLLER_BUTTON_PRESSED" } else { "CONTROLLER_BUTTON_RELEASED" }, *name, "controller"))?;
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghub_key_names() {
        assert_eq!(key_vk(&Value::String(Lua::new().create_string("lshift").unwrap())), Some(0xA0));
        assert_eq!(key_vk(&Value::String(Lua::new().create_string("w").unwrap())), Some(0x57));
        assert_eq!(key_vk(&Value::String(Lua::new().create_string("F5").unwrap())), Some(0x74));
        assert_eq!(btn_by_name("DPad_Up"), Some(Btn::DUp));
    }

    #[test]
    fn start_stop_button_fires_once_per_press() {
        let def = |name: &str, key: Option<u16>, pad: Option<Btn>| ScriptDef { name: name.into(), code: String::new(), toggle_key: key, toggle_pad: pad };
        let list = vec![def("toggle-k", Some(0x77), None), def("toggle-p", None, Some(Btn::LB)), def("toggle-none", None, None)];
        let names = |key: bool, pad: bool, quiet: bool| toggled(&list, &|vk| key && vk == 0x77, &|b| pad && b == Btn::LB, quiet).into_iter().map(|d| d.name).collect::<Vec<_>>();
        // Already held when first seen: nothing. Released, then pressed: once, and not again while held.
        assert!(names(true, false, false).is_empty());
        assert!(names(false, false, false).is_empty());
        assert_eq!(names(true, false, false), vec!["toggle-k"]);
        assert!(names(true, false, false).is_empty());
        // A controller button works the same way, and each script only answers to its own.
        assert_eq!(names(true, true, false), vec!["toggle-p"]);
        // With Padloom in front a press is only noted, so it doesn't fire then or afterwards.
        assert!(names(false, false, false).is_empty());
        assert!(names(true, true, true).is_empty());
        assert!(names(true, true, false).is_empty());
    }

    #[test]
    fn scripts_know_every_controller() {
        use crate::model::ControllerKind::*;
        assert_eq!([kind_name(Xbox, false), kind_name(PlayStation, false), kind_name(PlayStation, true), kind_name(PlayStation4, false)], ["Xbox", "DualSense", "DualSense Edge", "DualShock 4"]);
        // Every button has a name scripts can use, and that name finds the button again.
        for b in Btn::ALL {
            assert_eq!(btn_by_name(btn_name(b)), Some(b), "{b:?}");
        }
        // PlayStation names work too.
        assert_eq!([btn_by_name("Cross"), btn_by_name("Triangle"), btn_by_name("L1"), btn_by_name("Options"), btn_by_name("PS"), btn_by_name("Mute")], [Some(Btn::A), Some(Btn::Y), Some(Btn::LB), Some(Btn::Start), Some(Btn::Guide), Some(Btn::Misc1)]);
    }

    #[test]
    fn release_build_survives_script_errors() {
        // Luau raises errors as C++ exceptions. With panic = "abort" one passing through a script
        // function (Sleep being told to stop, say) closes the whole app.
        let manifest = include_str!("../Cargo.toml");
        assert!(!manifest.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("panic") && l.contains("abort")));
    }

    #[test]
    fn script_runs_and_stops() {
        set_allowed(false); // nothing reaches the real mouse or keyboard
        let def = ScriptDef { name: "t".into(), code: "OutputLogMessage(\"hi %d\\n\", 5)\nfunction OnEvent(e) while true do end end".into(), ..Default::default() };
        start(&def);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(log("t"), vec!["hi 5".to_string()]);
        assert!(is_running("t"));
        stop("t");
        std::thread::sleep(Duration::from_millis(200));
        assert!(!is_running("t"));
        set_allowed(true);
    }
}
