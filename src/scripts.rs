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
    /// Inputs that start and stop the script. Any one of them does.
    pub hotkeys: Vec<Hotkey>,
    /// Whether a hotkey switches the script on and off, or runs it only while held.
    pub mode: HotMode,
    /// Mouse precision: MoveMouseRelative counts in 1/this of a pixel. 1, 10, 100 or 1000;
    /// anything else (0 in a script saved before this existed) is 1, a whole pixel as always.
    pub precision: u16,
    /// How 1.26.1 saved its single key and controller button. Read, moved into `hotkeys`, never written.
    #[serde(skip_serializing)]
    pub(crate) toggle_key: Option<u16>,
    #[serde(skip_serializing)]
    pub(crate) toggle_pad: Option<Btn>,
}

impl ScriptDef {
    /// The script's mouse precision, always one of PRECISIONS.
    pub fn mouse_precision(&self) -> u16 {
        if PRECISIONS.contains(&self.precision) { self.precision } else { 1 }
    }

    /// Brings a script saved by an older version up to date.
    pub fn migrate(&mut self) {
        let old = [self.toggle_key.take().map(HotInput::Key), self.toggle_pad.take().map(HotInput::Pad)];
        for input in old.into_iter().flatten() {
            let hk = Hotkey { mods: Vec::new(), input };
            if !self.hotkeys.contains(&hk) {
                self.hotkeys.push(hk);
            }
        }
    }
}

/// The mouse precisions a script can have.
pub const PRECISIONS: [u16; 4] = [1, 10, 100, 1000];

/// Relative mouse movement in fractions of a pixel. At precision 100, moving by 150 is 1.5
/// pixels: the whole pixel goes out now and the half is kept for the next call, so nothing is
/// ever lost or made up. Each direction keeps its own remainder.
pub struct FineMove {
    precision: u16,
    /// What is owed and not yet moved, in millionths of a pixel: [across, down]. Whole numbers,
    /// so adding up never drifts.
    owed: [i64; 2],
}

/// Millionths of a pixel in a pixel.
const MICRO: i64 = 1_000_000;

impl FineMove {
    pub fn new(precision: u16) -> Self {
        Self { precision: if PRECISIONS.contains(&precision) { precision } else { 1 }, owed: [0; 2] }
    }

    pub fn precision(&self) -> u16 {
        self.precision
    }

    /// Changes the precision, dropping what was owed at the old one. False if it isn't one of PRECISIONS.
    pub fn set_precision(&mut self, precision: u16) -> bool {
        let ok = PRECISIONS.contains(&precision);
        if ok {
            *self = Self::new(precision);
        }
        ok
    }

    /// Forgets what is owed (the script was stopped, or is not allowed to move the mouse now).
    pub fn reset(&mut self) {
        self.owed = [0; 2];
    }

    /// What is owed and not yet moved, in pixels.
    pub fn remainder(&self) -> (f64, f64) {
        (self.owed[0] as f64 / MICRO as f64, self.owed[1] as f64 / MICRO as f64)
    }

    /// Takes a movement in the script's units and gives the whole pixels to move now.
    pub fn step(&mut self, x: f64, y: f64) -> (i32, i32) {
        // At 1 a script behaves exactly as it always has: each call rounded on its own.
        if self.precision == 1 {
            return (x.round() as i32, y.round() as i32);
        }
        let per_unit = MICRO / self.precision as i64;
        let mut out = [0i32; 2];
        for (i, v) in [x, y].into_iter().enumerate() {
            if !v.is_finite() {
                continue;
            }
            self.owed[i] = self.owed[i].saturating_add((v * per_unit as f64).round() as i64);
            // Towards zero, so left and right, up and down behave the same.
            let whole = self.owed[i] / MICRO;
            self.owed[i] -= whole * MICRO;
            out[i] = whole.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        }
        (out[0], out[1])
    }
}

/// What a hotkey listens for.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum HotInput {
    /// A keyboard key or mouse button, by Windows virtual-key code.
    Key(u16),
    Pad(Btn),
    /// An analogue trigger: 0 left, 1 right.
    Trigger(u8),
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HotMode {
    /// Press to start, press again to stop.
    #[default]
    Toggle,
    /// Runs while held.
    Hold,
}

/// One input, with the modifier keys that must be held with it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Hotkey {
    /// Modifiers by group: 0x11 Ctrl, 0x10 Shift, 0x12 Alt, 0x5B Win. Either side counts.
    #[serde(default)]
    pub mods: Vec<u16>,
    pub input: HotInput,
}

/// The modifier groups: the code a hotkey stores, its name, and the keys that count as it.
const MODS: [(u16, &str, [u16; 3]); 4] = [(0x11, "Ctrl", [0x11, 0xA2, 0xA3]), (0x10, "Shift", [0x10, 0xA0, 0xA1]), (0x12, "Alt", [0x12, 0xA4, 0xA5]), (0x5B, "Win", [0x5B, 0x5B, 0x5C])];

/// The modifier group a key belongs to, if it is a modifier.
fn mod_group(vk: u16) -> Option<u16> {
    MODS.iter().find(|m| m.2.contains(&vk)).map(|m| m.0)
}

/// The state of every input a hotkey can use, at one moment.
pub struct Inputs<'a> {
    pub key: &'a dyn Fn(u16) -> bool,
    pub pad: Option<PadSnapshot>,
}

impl Inputs<'_> {
    fn modifier(&self, group: u16) -> bool {
        MODS.iter().find(|m| m.0 == group).is_some_and(|m| m.2.iter().any(|vk| (self.key)(*vk)))
    }
    /// The modifier groups held now, in the usual order.
    pub fn modifiers(&self) -> Vec<u16> {
        MODS.iter().map(|m| m.0).filter(|g| self.modifier(*g)).collect()
    }
}

/// The name of a modifier group.
pub fn mod_name(group: u16) -> &'static str {
    MODS.iter().find(|m| m.0 == group).map_or("?", |m| m.1)
}

impl Hotkey {
    /// How the hotkey reads on screen: "Ctrl + Shift + F8", "LB", "RT".
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = self.mods.iter().map(|m| mod_name(*m).to_string()).collect();
        parts.push(match self.input {
            HotInput::Key(vk) => crate::keys::name(vk),
            HotInput::Pad(b) => btn_name(b).to_string(),
            HotInput::Trigger(i) => if i == 0 { "LT" } else { "RT" }.to_string(),
        });
        parts.join(" + ")
    }

    /// Whether the hotkey is held. A trigger counts from 60% and lets go under 40%, so a trigger
    /// resting near the middle doesn't flicker; `was` says which of the two applies.
    pub(crate) fn down(&self, inp: &Inputs, was: bool) -> bool {
        let main = match self.input {
            HotInput::Key(vk) => (inp.key)(vk),
            HotInput::Pad(b) => inp.pad.is_some_and(|p| p.buttons[b.index()]),
            HotInput::Trigger(i) => inp.pad.is_some_and(|p| p.triggers[(i as usize).min(1)] > if was { 0.4 } else { 0.6 }),
        };
        main && self.mods.iter().all(|m| inp.modifier(*m))
    }
}

/// Works out a hotkey from what is pressed, for the "press any button" picker. Feed it the inputs
/// every frame until it answers.
#[derive(Clone, Default)]
pub struct Picker {
    /// Nothing counts until everything has been let go once, so the click that opened the picker
    /// and keys already held are not taken.
    armed: bool,
    /// Modifier keys pressed on their own so far, in order: let go, the last becomes the hotkey.
    alone: Vec<u16>,
}

impl Picker {
    pub fn step(&mut self, inp: &Inputs) -> Option<Hotkey> {
        // Left click is left out: it is how the page itself is used.
        let key = (0x02u16..=0xFE).find(|vk| mod_group(*vk).is_none() && (inp.key)(*vk)).map(HotInput::Key);
        let pad = inp.pad.and_then(|p| Btn::ALL.into_iter().find(|b| p.buttons[b.index()]).map(HotInput::Pad).or_else(|| (0..2u8).find(|i| p.triggers[*i as usize] > 0.6).map(HotInput::Trigger)));
        let main = key.or(pad);
        // The sided modifier keys held, so a modifier on its own can be the hotkey too.
        let sided: Vec<u16> = [0xA2, 0xA3, 0xA0, 0xA1, 0xA4, 0xA5, 0x5B, 0x5C].into_iter().filter(|vk| (inp.key)(*vk)).collect();
        if !self.armed {
            self.armed = main.is_none() && sided.is_empty() && inp.modifiers().is_empty();
            return None;
        }
        if let Some(input) = main {
            return Some(Hotkey { mods: inp.modifiers(), input });
        }
        if !sided.is_empty() {
            for vk in sided {
                if !self.alone.contains(&vk) {
                    self.alone.push(vk);
                }
            }
            return None;
        }
        // Modifiers were pressed and let go with nothing else: the last one is the hotkey, the
        // others are held with it.
        let last = self.alone.pop()?;
        let mut mods: Vec<u16> = self.alone.drain(..).filter_map(mod_group).filter(|g| Some(*g) != mod_group(last)).collect();
        mods.sort_by_key(|g| MODS.iter().position(|m| m.0 == *g));
        mods.dedup();
        Some(Hotkey { mods, input: HotInput::Key(last) })
    }
}

/// Latest controller state, written by the engine each tick.
static PAD: Mutex<Option<PadSnapshot>> = Mutex::new(None);
/// Off while rebinding is paused (mapping off, or "only in games" and no game in front).
static ALLOWED: AtomicBool = AtomicBool::new(true);
static RUNNING: Mutex<Option<HashMap<String, (Arc<AtomicBool>, Instant)>>> = Mutex::new(None);
/// How many running scripts hold each key or mouse button down. A key goes up only when the last
/// script holding it lets go, so one script releasing can't drop what another still holds.
static HELD: Mutex<Option<HashMap<u16, u32>>> = Mutex::new(None);
/// Most a single script's memory may grow to, so a runaway one stops itself, not Padloom.
const MEMORY_LIMIT: usize = 256 * 1024 * 1024;

/// One script's press or release of a key, counted with every other script's. Returns whether the
/// key event should be sent: every press is, a release only when no other script holds the key.
fn hold(vk: u16, down: bool) -> bool {
    let mut g = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if down {
        *m.entry(vk).or_insert(0) += 1;
        return true;
    }
    match m.get_mut(&vk) {
        Some(n) if *n > 1 => {
            *n -= 1;
            false
        }
        _ => {
            m.remove(&vk);
            true
        }
    }
}
static LOGS: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);
/// Which controller the pad state comes from: "Xbox", "DualSense", "DualSense Edge", "DualShock 4"
/// or "Switch". Empty with none connected.
static PAD_KIND: Mutex<&'static str> = Mutex::new("");
/// The saved scripts, for their start/stop buttons. Read from disk the first time it is needed.
static LIBRARY: Mutex<Option<Vec<ScriptDef>>> = Mutex::new(None);
/// Whether each start/stop button was down on the last look, by script name.
static TOGGLE_WAS: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// Tells the hotkeys about a changed script list (the Scripts page calls it on every edit).
pub fn set_library(list: &[ScriptDef]) {
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = Some(list.to_vec());
}

/// What a hotkey asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HotAct {
    Start,
    Stop,
}

/// Starts and stops scripts by their hotkeys. Called every engine tick. With `quiet` (Padloom
/// itself in front) nothing starts or toggles, so choosing a hotkey doesn't run the script.
pub fn poll_hotkeys(quiet: bool) {
    let list = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(crate::storage::load_scripts).clone();
    if list.iter().all(|d| d.hotkeys.is_empty()) {
        return;
    }
    // The hook sees what is really pressed even when a key Padloom sends would say otherwise;
    // Windows' own answer covers the moments the hook can't see (a game running as administrator).
    crate::kbm::observe();
    let key = |vk: u16| crate::kbm::pressed(vk) || crate::platform::key_is_down(vk);
    let inp = Inputs { key: &key, pad: pad_snapshot() };
    for (def, act) in decide(&list, &inp, quiet, allowed(), &is_running) {
        match act {
            HotAct::Start => start(&def),
            HotAct::Stop => stop(&def.name),
        }
    }
}

/// Whether the hotkey has just been pressed: true once per press, and never for a press made
/// while `quiet`. `was` is the caller's memory of it between calls (None before the first).
pub fn just_pressed(hk: &Hotkey, inp: &Inputs, quiet: bool, was: &mut Option<bool>) -> bool {
    let now = hk.down(inp, was.unwrap_or(false));
    let before = was.replace(now);
    now && before == Some(false) && !quiet
}

/// What each script's hotkeys ask for since the last call.
fn decide(list: &[ScriptDef], inp: &Inputs, quiet: bool, allowed: bool, running: &dyn Fn(&str) -> bool) -> Vec<(ScriptDef, HotAct)> {
    let mut was = TOGGLE_WAS.lock().unwrap_or_else(|e| e.into_inner());
    let was = was.get_or_insert_with(HashMap::new);
    was.retain(|name, _| list.iter().any(|d| &d.name == name));
    // Every hotkey held right now.
    let held: Vec<&Hotkey> = list.iter().flat_map(|d| d.hotkeys.iter().filter(|h| h.down(inp, was.get(&d.name).copied().unwrap_or(false)))).collect();
    // Ctrl+F8 is not also F8: a hotkey gives way to a held one on the same input that asks for more modifiers.
    let outranked = |h: &Hotkey| held.iter().any(|o| o.input == h.input && o.mods.len() > h.mods.len() && h.mods.iter().all(|m| o.mods.contains(m)));
    let mut out = Vec::new();
    for def in list.iter().filter(|d| !d.hotkeys.is_empty()) {
        let before = was.get(&def.name).copied();
        let now = def.hotkeys.iter().any(|h| h.down(inp, before.unwrap_or(false)) && !outranked(h));
        was.insert(def.name.clone(), now);
        // The first look never acts, so a hotkey already held when it is chosen does nothing; and
        // a held hotkey acts once, however long it is held.
        let Some(before) = before else { continue };
        let (pressed, released) = (now && !before, !now && before);
        let may_start = !quiet && allowed;
        match def.mode {
            HotMode::Toggle if pressed && !quiet => {
                if running(&def.name) {
                    out.push((def.clone(), HotAct::Stop));
                } else if may_start {
                    out.push((def.clone(), HotAct::Start));
                }
            }
            HotMode::Hold if pressed && may_start && !running(&def.name) => out.push((def.clone(), HotAct::Start)),
            // Letting go always stops it, wherever you are.
            HotMode::Hold if released && running(&def.name) => out.push((def.clone(), HotAct::Stop)),
            _ => {}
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

pub fn allowed() -> bool {
    ALLOWED.load(Ordering::Relaxed)
}

pub fn is_running(name: &str) -> bool {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(name))
}

pub fn log(name: &str) -> Vec<String> {
    // Dev aid: PADLOOM_SNAPSHOT_LOG=<lines> shows that many lines of made-up output.
    #[cfg(debug_assertions)]
    if let Some(n) = std::env::var("PADLOOM_SNAPSHOT_LOG").ok().and_then(|v| v.parse::<usize>().ok()) {
        return (1..=n).map(|i| if i % 7 == 0 { format!("Error: line {i}: something went wrong") } else { format!("dokkaebi | Primary | key:capslock | line {i} of made-up output that is long enough to show the width") }).collect();
    }
    LOGS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(name).cloned()).unwrap_or_default()
}

pub(crate) fn pad_snapshot() -> Option<PadSnapshot> {
    *PAD.lock().unwrap_or_else(|e| e.into_inner())
}

/// How much of a script's output is kept: the newest lines.
const LOG_LINES: usize = 1000;

fn push_log(name: &str, line: String) {
    let mut g = LOGS.lock().unwrap_or_else(|e| e.into_inner());
    let v = g.get_or_insert_with(HashMap::new).entry(name.to_string()).or_default();
    v.push(line);
    if v.len() > LOG_LINES {
        v.drain(..v.len() - 200);
    }
}

pub fn stop(name: &str) {
    if let Some((f, _)) = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(name)) {
        f.store(true, Ordering::Relaxed);
    }
}

/// Stops every running script.
pub fn stop_all() {
    if let Some(m) = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        for (_, (f, _)) in m.drain() {
            f.store(true, Ordering::Relaxed);
        }
    }
}

/// How long the script has been running, if it is.
pub fn running_for(name: &str) -> Option<Duration> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(name)).map(|(_, t)| t.elapsed())
}

/// The newest line of the script's output, without copying the rest.
pub fn last_line(name: &str) -> Option<String> {
    LOGS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(name)).and_then(|v| v.last().cloned())
}

/// Takes the script off the running list, if `flag` is still the run that is on it.
fn finished(name: &str, flag: &Arc<AtomicBool>) {
    let mut g = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = g.as_mut() {
        if m.get(name).is_some_and(|(f, _)| Arc::ptr_eq(f, flag)) {
            m.remove(name);
        }
    }
}

/// Starts a script on its own thread. It keeps running (answering events) until `stop`.
pub fn start(def: &ScriptDef) {
    stop(&def.name);
    let flag = Arc::new(AtomicBool::new(false));
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(def.name.clone(), (flag.clone(), Instant::now()));
    if let Some(m) = LOGS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&def.name);
    }
    crate::kbm::observe();
    let def = def.clone();
    let (name, mine) = (def.name.clone(), flag.clone());
    let spawned = std::thread::Builder::new().name("padloom-script".into()).spawn(move || {
        let held = Arc::new(Mutex::new(BTreeSet::new()));
        // Whatever goes wrong inside one script stays inside it: the others, and Padloom, carry on.
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&def, flag.clone(), held.clone())));
        match ran {
            Ok(Err(e)) if !flag.load(Ordering::Relaxed) => push_log(&def.name, format!("Error: {}", why(&e))),
            Err(_) => push_log(&def.name, "Error: the script stopped unexpectedly".into()),
            _ => {}
        }
        // Let go of anything the script left pressed, unless another script still holds it.
        let mut sink = WinSink::default();
        for vk in std::mem::take(&mut *held.lock().unwrap_or_else(|e| e.into_inner())) {
            if hold(vk, false) {
                sink.key(vk, false);
            }
        }
        finished(&def.name, &flag);
    });
    if spawned.is_err() {
        finished(&name, &mine);
        push_log(&name, "Error: Windows could not start another script".into());
    }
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

/// What went wrong in a script, in words. One that reaches its memory limit may leave no room to
/// write the message in, and Luau then hands back an empty one ("memory error: <nil>").
pub(crate) fn why(e: &mlua::Error) -> String {
    let text = e.to_string();
    let mut cause = e;
    while let mlua::Error::CallbackError { cause: inner, .. } = cause {
        cause = inner;
    }
    match cause {
        mlua::Error::MemoryError(_) if !text.contains("not enough memory") => "not enough memory".into(),
        _ => text,
    }
}

/// What `stop` looks like from inside the script: an error that unwinds out of everything.
const STOPPED: &str = "padloom: script stopped";

fn run(def: &ScriptDef, stop: Arc<AtomicBool>, held: Arc<Mutex<BTreeSet<u16>>>) -> mlua::Result<()> {
    let lua = Lua::new();
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let t0 = Instant::now();
    // Busy loops without Sleep still stop.
    {
        let stop = stop.clone();
        lua.set_interrupt(move |_| {
            if stop.load(Ordering::Relaxed) { Err(mlua::Error::runtime(STOPPED)) } else { Ok(mlua::VmState::Continue) }
        });
    }
    let g = lua.globals();
    // Lazy per-script cursor. Returns 1/2 for direct selection, 0 per wheel notch.
    let mut slot_reader = None;
    g.set("ReadSlotInput", lua.create_function_mut(move |_, ()| {
        Ok(slot_reader.get_or_insert_with(crate::kbm::SlotReader::new).read())
    })?)?;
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
            // A press is always sent; it is counted once, however often the script repeats it.
            let send = if down { !h.insert(vk) || hold(vk, true) } else if h.remove(&vk) { hold(vk, false) } else { return };
            if send {
                sink.lock().unwrap_or_else(|e| e.into_inner()).key(vk, down);
            }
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
        // A new one for every run, so nothing owed survives a stop or a restart.
        let fine = Arc::new(Mutex::new(FineMove::new(def.mouse_precision())));
        let (sink, f) = (sink.clone(), fine.clone());
        g.set("MoveMouseRelative", lua.create_function(move |_, (x, y): (f64, f64)| {
            let mut fine = f.lock().unwrap_or_else(|e| e.into_inner());
            if !allowed() {
                // Paused (mapping off, or no game in front): nothing moves and nothing is saved up.
                fine.reset();
                return Ok(());
            }
            let (dx, dy) = fine.step(x, y);
            // At precision 1 every call is sent, as before; above it, only when a pixel is due.
            if fine.precision() == 1 || dx != 0 || dy != 0 {
                sink.lock().unwrap_or_else(|e| e.into_inner()).mouse_move(dx, dy);
            }
            Ok(())
        })?)?;
        let f = fine.clone();
        g.set("SetMousePrecision", lua.create_function(move |_, n: f64| {
            let ok = n.fract() == 0.0 && (1.0..=1000.0).contains(&n) && f.lock().unwrap_or_else(|e| e.into_inner()).set_precision(n as u16);
            if ok { Ok(()) } else { Err(mlua::Error::runtime("SetMousePrecision takes 1, 10, 100 or 1000")) }
        })?)?;
        let f = fine.clone();
        g.set("GetMousePrecision", lua.create_function(move |_, ()| Ok(f.lock().unwrap_or_else(|e| e.into_inner()).precision()))?)?;
        g.set("GetMouseRemainder", lua.create_function(move |_, ()| Ok(fine.lock().unwrap_or_else(|e| e.into_inner()).remainder()))?)?;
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
    fn a_key_two_scripts_hold_goes_up_with_the_last_one() {
        // A key no other test presses.
        let vk = 0xE8;
        assert!(hold(vk, true));
        assert!(hold(vk, true));
        assert!(!hold(vk, false), "the other script still holds it");
        assert!(hold(vk, false));
        // Letting go of what nobody holds is still sent, and leaves nothing behind.
        assert!(hold(vk, false));
        assert!(HELD.lock().unwrap().as_ref().is_some_and(|m| !m.contains_key(&vk)));
    }

    #[test]
    fn scripts_run_side_by_side_and_one_failing_leaves_the_rest() {
        let _g = alone();
        let names: Vec<String> = (0..12).map(|i| format!("side-by-side {i}")).collect();
        for (i, name) in names.iter().enumerate() {
            let code = if i == 5 { "error('boom')".to_string() } else { format!("n = 0\nfunction OnEvent(e) OutputLogMessage('up {i}') end") };
            start(&ScriptDef { name: name.clone(), code, ..Default::default() });
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) && (is_running(&names[5]) || names.iter().enumerate().any(|(i, n)| i != 5 && last_line(n).is_none())) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!is_running(&names[5]));
        assert!(last_line(&names[5]).is_some_and(|l| l.starts_with("Error")));
        for (i, n) in names.iter().enumerate().filter(|(i, _)| *i != 5) {
            assert!(is_running(n), "{n} should still be running");
            assert_eq!(last_line(n), Some(format!("up {i}")));
            assert!(running_for(n).is_some());
        }
        for n in &names {
            stop(n);
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) && names.iter().any(|n| is_running(n)) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(names.iter().all(|n| !is_running(n)));
    }

    #[test]
    fn a_script_that_eats_memory_stops_itself() {
        let _g = alone();
        // In big pieces, and in small ones that leave no room to write the message in.
        for (name, code) in [("memory eater", "local t = {} while true do t[#t + 1] = string.rep('x', 1048576) .. #t end"), ("memory nibbler", "local last = nil while true do last = { last, 1, 2, 3, 4, 5, 6, 7 } end")] {
            start(&ScriptDef { name: name.into(), code: code.into(), ..Default::default() });
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(20) && is_running(name) {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!is_running(name));
            let said = last_line(name).unwrap_or_default();
            assert!(said.starts_with("Error") && said.contains("not enough memory"), "{name}: {said}");
        }
    }

    /// Whether scripts may send input is one switch for the whole program, so tests that flip
    /// it take turns.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn ghub_key_names() {
        assert_eq!(key_vk(&Value::String(Lua::new().create_string("lshift").unwrap())), Some(0xA0));
        assert_eq!(key_vk(&Value::String(Lua::new().create_string("w").unwrap())), Some(0x57));
        assert_eq!(key_vk(&Value::String(Lua::new().create_string("F5").unwrap())), Some(0x74));
        assert_eq!(btn_by_name("DPad_Up"), Some(Btn::DUp));
    }

    fn hk(mods: &[u16], input: HotInput) -> Hotkey {
        Hotkey { mods: mods.to_vec(), input }
    }
    fn script(name: &str, mode: HotMode, hotkeys: Vec<Hotkey>) -> ScriptDef {
        ScriptDef { name: name.into(), code: "while true do Sleep(5) end".into(), hotkeys, mode, ..Default::default() }
    }
    /// What `decide` asks for with these keys held and this controller state.
    fn acts(list: &[ScriptDef], keys: &[u16], pad: Option<PadSnapshot>, quiet: bool, allowed: bool, running: &[&str]) -> Vec<(String, HotAct)> {
        let key = |vk: u16| keys.contains(&vk);
        decide(list, &Inputs { key: &key, pad }, quiet, allowed, &|n| running.contains(&n)).into_iter().map(|(d, a)| (d.name, a)).collect()
    }
    fn pad_with(buttons: &[Btn], triggers: [f32; 2]) -> Option<PadSnapshot> {
        let mut p = PadSnapshot::default();
        for b in buttons {
            p.buttons[b.index()] = true;
        }
        p.triggers = triggers;
        Some(p)
    }

    #[test]
    fn toggle_hotkey_fires_once_per_press() {
        let list = [script("hk-toggle", HotMode::Toggle, vec![hk(&[], HotInput::Key(0x77))])];
        let on = |name: &str, a| vec![(name.to_string(), a)];
        // Already held when first seen: nothing. Let go, then pressed: starts, once, however long it is held.
        assert!(acts(&list, &[0x77], None, false, true, &[]).is_empty());
        assert!(acts(&list, &[], None, false, true, &[]).is_empty());
        assert_eq!(acts(&list, &[0x77], None, false, true, &[]), on("hk-toggle", HotAct::Start));
        for _ in 0..50 {
            assert!(acts(&list, &[0x77], None, false, true, &["hk-toggle"]).is_empty());
        }
        // The next press stops it.
        assert!(acts(&list, &[], None, false, true, &["hk-toggle"]).is_empty());
        assert_eq!(acts(&list, &[0x77], None, false, true, &["hk-toggle"]), on("hk-toggle", HotAct::Stop));
    }

    #[test]
    fn a_lone_hotkey_fires_once_per_press() {
        let hotkey = hk(&[0x12], HotInput::Key(0x78));
        let mut was = None;
        let mut press = |keys: &[u16], quiet: bool| {
            let key = |vk: u16| keys.contains(&vk);
            just_pressed(&hotkey, &Inputs { key: &key, pad: None }, quiet, &mut was)
        };
        // Held when first seen: nothing. Then once per press, and only with its modifier.
        assert!(!press(&[0xA4, 0x78], false));
        assert!(!press(&[], false));
        assert!(!press(&[0x78], false));
        assert!(!press(&[], false));
        assert!(press(&[0xA4, 0x78], false));
        assert!(!press(&[0xA4, 0x78], false));
        // A press made while Padloom is in front is ignored, also once Padloom is left.
        assert!(!press(&[], false));
        assert!(!press(&[0xA4, 0x78], true));
        assert!(!press(&[0xA4, 0x78], false));
    }

    #[test]
    fn hold_hotkey_runs_only_while_held() {
        let list = [script("hk-hold", HotMode::Hold, vec![hk(&[], HotInput::Key(0x05))])];
        assert!(acts(&list, &[], None, false, true, &[]).is_empty());
        assert_eq!(acts(&list, &[0x05], None, false, true, &[]), vec![("hk-hold".to_string(), HotAct::Start)]);
        assert!(acts(&list, &[0x05], None, false, true, &["hk-hold"]).is_empty());
        assert_eq!(acts(&list, &[], None, false, true, &["hk-hold"]), vec![("hk-hold".to_string(), HotAct::Stop)]);
        // Letting go stops it even with Padloom in front or mapping paused.
        acts(&list, &[0x05], None, false, true, &[]);
        assert_eq!(acts(&list, &[], None, true, false, &["hk-hold"]), vec![("hk-hold".to_string(), HotAct::Stop)]);
    }

    #[test]
    fn hotkeys_respect_focus_and_mapping() {
        let list = [script("hk-focus", HotMode::Toggle, vec![hk(&[], HotInput::Key(0x78))])];
        assert!(acts(&list, &[], None, false, true, &[]).is_empty());
        // Padloom in front: the press is only noted, and holding on afterwards doesn't fire either.
        assert!(acts(&list, &[0x78], None, true, true, &[]).is_empty());
        assert!(acts(&list, &[0x78], None, false, true, &[]).is_empty());
        // Mapping off, or "only in games" with no game in front: nothing starts, but a running script can be stopped.
        assert!(acts(&list, &[], None, false, false, &[]).is_empty());
        assert!(acts(&list, &[0x78], None, false, false, &[]).is_empty());
        assert!(acts(&list, &[], None, false, false, &["hk-focus"]).is_empty());
        assert_eq!(acts(&list, &[0x78], None, false, false, &["hk-focus"]), vec![("hk-focus".to_string(), HotAct::Stop)]);
    }

    #[test]
    fn modifiers_controller_buttons_and_triggers() {
        let list = [
            script("hk-plain", HotMode::Toggle, vec![hk(&[], HotInput::Key(0x77))]),
            script("hk-combo", HotMode::Toggle, vec![hk(&[0x11, 0x10], HotInput::Key(0x77))]),
            script("hk-pad", HotMode::Toggle, vec![hk(&[], HotInput::Pad(Btn::LB)), hk(&[], HotInput::Trigger(1))]),
        ];
        let names = |keys: &[u16], pad| acts(&list, keys, pad, false, true, &[]).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert!(names(&[], pad_with(&[], [0.0, 0.0])).is_empty());
        // The plain key alone starts only the plain script; another modifier held with it doesn't stop it working.
        assert_eq!(names(&[0x77], None), ["hk-plain"]);
        assert!(names(&[], None).is_empty());
        assert_eq!(names(&[0x77, 0xA4], None), ["hk-plain"]);
        assert!(names(&[], None).is_empty());
        // The full combination (either Ctrl, either Shift) starts only the combination script.
        assert_eq!(names(&[0xA3, 0xA0, 0x77], None), ["hk-combo"]);
        assert!(names(&[], None).is_empty());
        // Part of the combination is not the combination.
        assert_eq!(names(&[0xA2, 0x77], None), ["hk-plain"]);
        assert!(names(&[], None).is_empty());
        // Either of a script's hotkeys works: a controller button, or a trigger pulled past 60%.
        assert_eq!(names(&[], pad_with(&[Btn::LB], [0.0, 0.0])), ["hk-pad"]);
        assert!(names(&[], pad_with(&[], [0.0, 0.0])).is_empty());
        assert!(names(&[], pad_with(&[], [0.0, 0.5])).is_empty());
        assert_eq!(names(&[], pad_with(&[], [0.0, 0.7])), ["hk-pad"]);
        // A trigger hovering around the middle doesn't press again until it has been let go under 40%.
        assert!(names(&[], pad_with(&[], [0.0, 0.45])).is_empty());
        assert!(names(&[], pad_with(&[], [0.0, 0.7])).is_empty());
        assert!(names(&[], pad_with(&[], [0.0, 0.3])).is_empty());
        assert_eq!(names(&[], pad_with(&[], [0.0, 0.7])), ["hk-pad"]);
        // No controller: its hotkeys are simply never pressed.
        assert!(names(&[], None).is_empty());
    }

    #[test]
    fn picker_takes_any_input_with_its_modifiers() {
        let pick = |frames: &[(&[u16], Option<PadSnapshot>)]| {
            let mut p = Picker::default();
            frames.iter().find_map(|(keys, pad)| {
                let key = |vk: u16| keys.contains(&vk);
                p.step(&Inputs { key: &key, pad: *pad })
            })
        };
        let none: &[u16] = &[];
        // Whatever is held when the picker opens (the click, a key) is ignored until it is let go.
        assert_eq!(pick(&[(&[0x77], None), (&[0x77], None), (&[0x77, 0x78], None)]), None);
        assert_eq!(pick(&[(&[0x77], None), (none, None), (&[0x77], None)]), Some(hk(&[], HotInput::Key(0x77))));
        // Every key Windows has a code for, and the extra mouse buttons; never a bare left click.
        for vk in (0x02u16..=0xFE).filter(|vk| mod_group(*vk).is_none()) {
            assert_eq!(pick(&[(none, None), (&[vk], None)]), Some(hk(&[], HotInput::Key(vk))), "key {vk:#x}");
        }
        assert_eq!(pick(&[(none, None), (&[0x01], None), (none, None)]), None);
        // Modifiers held first join the hotkey, as their group whichever side was used.
        assert_eq!(pick(&[(none, None), (&[0x11, 0xA3], None), (&[0x11, 0xA3, 0x10, 0xA0], None), (&[0x11, 0xA3, 0x10, 0xA0, 0x06], None)]), Some(hk(&[0x11, 0x10], HotInput::Key(0x06))));
        // A modifier pressed and let go on its own is the hotkey itself, side and all.
        assert_eq!(pick(&[(none, None), (&[0x12, 0xA5], None), (none, None)]), Some(hk(&[], HotInput::Key(0xA5))));
        assert_eq!(pick(&[(none, None), (&[0x11, 0xA2], None), (&[0x11, 0xA2, 0x10, 0xA0], None), (none, None)]), Some(hk(&[0x11], HotInput::Key(0xA0))));
        // Controller buttons and triggers, with keyboard modifiers if held.
        assert_eq!(pick(&[(none, pad_with(&[], [0.0, 0.0])), (none, pad_with(&[Btn::Touchpad], [0.0, 0.0]))]), Some(hk(&[], HotInput::Pad(Btn::Touchpad))));
        assert_eq!(pick(&[(none, pad_with(&[], [0.2, 0.0])), (&[0x12, 0xA4], pad_with(&[], [0.9, 0.0]))]), Some(hk(&[0x12], HotInput::Trigger(0))));
        // A trigger already pulled when the picker opens waits to be let go.
        assert_eq!(pick(&[(none, pad_with(&[], [0.0, 0.9])), (none, pad_with(&[], [0.0, 0.9]))]), None);
        assert_eq!(hk(&[0x11, 0x10], HotInput::Key(0x77)).label(), "Ctrl + Shift + F8");
        assert_eq!([hk(&[], HotInput::Pad(Btn::LB)).label(), hk(&[0x12], HotInput::Trigger(1)).label()], ["LB", "Alt + RT"]);
    }

    #[test]
    fn hotkeys_are_saved_with_each_script_and_come_back() {
        let list = vec![
            script("One", HotMode::Hold, vec![hk(&[0x11], HotInput::Key(0x77)), hk(&[], HotInput::Trigger(0))]),
            script("Two", HotMode::Toggle, vec![hk(&[], HotInput::Pad(Btn::Guide))]),
            script("Three", HotMode::Toggle, vec![]),
        ];
        let saved = serde_json::to_vec_pretty(&list).unwrap();
        let mut back: Vec<ScriptDef> = serde_json::from_slice(&saved).unwrap();
        back.iter_mut().for_each(ScriptDef::migrate);
        assert_eq!(back, list);
        // Rebinding one script changes only that script.
        let mut edited = back.clone();
        edited[1].hotkeys[0] = hk(&[0x10], HotInput::Key(0x05));
        let again: Vec<ScriptDef> = serde_json::from_slice(&serde_json::to_vec(&edited).unwrap()).unwrap();
        assert_eq!(again[1].hotkeys, vec![hk(&[0x10], HotInput::Key(0x05))]);
        assert_eq!((&again[0], &again[2]), (&list[0], &list[2]));
        // A script saved before hotkeys existed loads as it was, with none.
        let old: Vec<ScriptDef> = serde_json::from_str(r#"[{"name":"Old","code":"x = 1"}]"#).unwrap();
        assert_eq!((old[0].name.as_str(), old[0].code.as_str(), old[0].hotkeys.len(), old[0].mode), ("Old", "x = 1", 0, HotMode::Toggle));
        // 1.26.1 saved one key and one controller button: both carry over, and the old fields are not written again.
        let mut v1: Vec<ScriptDef> = serde_json::from_str(r#"[{"name":"Was","code":"","toggle_key":119,"toggle_pad":"LB"}]"#).unwrap();
        v1[0].migrate();
        assert_eq!(v1[0].hotkeys, vec![hk(&[], HotInput::Key(0x77)), hk(&[], HotInput::Pad(Btn::LB))]);
        let text = serde_json::to_string(&v1).unwrap();
        assert!(!text.contains("toggle_key") && !text.contains("toggle_pad"));
    }

    #[test]
    fn a_hotkey_starts_and_shuts_down_a_real_script() {
        let _alone = alone();
        set_allowed(false); // nothing reaches the real mouse or keyboard
        // The script holds a key and loops forever; only being stopped ends it.
        let def = ScriptDef { name: "hk-live".into(), code: "PressKey(\"a\")\nwhile true do Sleep(5) end".into(), hotkeys: vec![hk(&[], HotInput::Key(0x79))], mode: HotMode::Hold, ..Default::default() };
        let list = [def];
        let run = |keys: &[u16]| {
            let key = |vk: u16| keys.contains(&vk);
            for (d, a) in decide(&list, &Inputs { key: &key, pad: None }, false, true, &is_running) {
                match a {
                    HotAct::Start => start(&d),
                    HotAct::Stop => stop(&d.name),
                }
            }
        };
        run(&[]);
        run(&[0x79]);
        std::thread::sleep(Duration::from_millis(150));
        assert!(is_running("hk-live"));
        // Held: it keeps running and is not started a second time.
        run(&[0x79]);
        assert!(is_running("hk-live"));
        // Let go: it is told to stop, and its thread ends without an error in the log.
        run(&[]);
        assert!(!is_running("hk-live"));
        std::thread::sleep(Duration::from_millis(200));
        assert!(log("hk-live").iter().all(|l| !l.starts_with("Error")), "{:?}", log("hk-live"));
        set_allowed(true);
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

    /// Every pixel a run of moves sends, added up.
    fn total(fine: &mut FineMove, moves: &[(f64, f64)]) -> (i64, i64) {
        moves.iter().fold((0, 0), |(a, b), (x, y)| {
            let (dx, dy) = fine.step(*x, *y);
            (a + dx as i64, b + dy as i64)
        })
    }

    #[test]
    fn precision_one_is_exactly_the_old_behaviour() {
        // Each call rounded on its own, nothing carried: what scripts have always got.
        let mut f = FineMove::new(1);
        for (x, y) in [(0.0, 0.0), (3.0, -7.0), (0.4, 0.6), (-0.5, 0.5), (2.5, -2.5), (1e12, -1e12)] {
            assert_eq!(f.step(x, y), (f64::round(x) as i32, f64::round(y) as i32));
            assert_eq!(f.remainder(), (0.0, 0.0));
        }
        // A script saved before precision existed, or with a number that isn't offered, is at 1.
        let old: ScriptDef = serde_json::from_str(r#"{"name":"Old","code":"MoveMouseRelative(1, 2)"}"#).unwrap();
        assert_eq!((old.precision, old.mouse_precision()), (0, 1));
        assert_eq!([7u16, 50, 2000].map(|p| ScriptDef { precision: p, ..Default::default() }.mouse_precision()), [1, 1, 1]);
        assert_eq!(FineMove::new(7).precision(), 1);
        // The setting is saved with the script and comes back.
        let def = ScriptDef { name: "P".into(), precision: 100, ..Default::default() };
        let back: ScriptDef = serde_json::from_str(&serde_json::to_string(&def).unwrap()).unwrap();
        assert_eq!(back.mouse_precision(), 100);
    }

    #[test]
    fn whole_numbers_move_fractions_of_a_pixel() {
        for precision in [10u16, 100, 1000] {
            let p = precision as f64;
            let mut f = FineMove::new(precision);
            // One unit is 1/precision of a pixel: nothing moves until a whole pixel is owed.
            for n in 1..precision {
                assert_eq!(f.step(1.0, 0.0), (0, 0), "{precision}: unit {n}");
            }
            assert_eq!(f.step(1.0, 0.0), (1, 0));
            assert_eq!(f.remainder(), (0.0, 0.0));
            // A pixel and a half: one now, the half kept, and the next half completes it.
            assert_eq!(f.step(0.0, 1.5 * p), (0, 1));
            assert_eq!(f.remainder(), (0.0, 0.5));
            assert_eq!(f.step(0.0, 0.5 * p), (0, 1));
            // Many small moves add up to exactly what was asked, with nothing lost or added.
            let mut f = FineMove::new(precision);
            assert_eq!(total(&mut f, &vec![(3.0, -7.0); 10 * precision as usize]), (30, -70));
            assert_eq!(f.remainder(), (0.0, 0.0));
        }
    }

    #[test]
    fn each_direction_keeps_its_own_remainder_and_both_signs_match() {
        let mut f = FineMove::new(100);
        // Across and down are counted apart.
        assert_eq!(f.step(60.0, 0.0), (0, 0));
        assert_eq!(f.step(0.0, 60.0), (0, 0));
        assert_eq!(f.remainder(), (0.6, 0.6));
        assert_eq!(f.step(60.0, 0.0), (1, 0));
        assert_eq!(f.remainder(), (0.2, 0.6));
        // Left and up are the mirror image of right and down.
        let (mut a, mut b) = (FineMove::new(1000), FineMove::new(1000));
        for step in [1.0, 999.0, 1500.0, 250.0, 4321.0, 7.0] {
            let ((px, py), (nx, ny)) = (a.step(step, step), b.step(-step, -step));
            assert_eq!((px, py), (-nx, -ny));
            assert_eq!(a.remainder().0, -b.remainder().0);
        }
        // Changing direction uses up what was owed instead of jumping: 0.9 right then 0.9 left is nothing.
        let mut f = FineMove::new(10);
        assert_eq!([f.step(9.0, 0.0), f.step(-9.0, 0.0)], [(0, 0), (0, 0)]);
        assert_eq!(f.remainder(), (0.0, 0.0));
        // Jittering either side of nothing never moves the mouse.
        assert_eq!(total(&mut f, &[(4.0, -4.0), (-4.0, 4.0)].repeat(500)), (0, 0));
    }

    #[test]
    fn the_same_distance_whatever_the_rate() {
        // 1.25 pixels a millisecond for a second, sent every 1, 2, 4, 5 and 8 ms: always 1250.
        for every in [1u32, 2, 4, 5, 8] {
            let mut f = FineMove::new(100);
            let moves = vec![(125.0 * every as f64, -125.0 * every as f64); (1000 / every) as usize];
            assert_eq!(total(&mut f, &moves), (1250, -1250), "every {every} ms");
        }
        // Long runs don't drift: a million moves of a thousandth of a pixel is a thousand pixels.
        let mut f = FineMove::new(1000);
        assert_eq!(total(&mut f, &vec![(1.0, 1.0); 1_000_000]), (1000, 1000));
        // Nonsense from a script moves nothing and breaks nothing.
        assert_eq!(f.step(f64::NAN, f64::INFINITY), (0, 0));
        assert_eq!(f.step(1000.0, -1000.0), (1, -1));
    }

    #[test]
    fn what_is_owed_is_dropped_on_reset_and_precision_change() {
        let mut f = FineMove::new(100);
        f.step(99.0, -99.0);
        f.reset();
        assert_eq!(f.remainder(), (0.0, 0.0));
        assert_eq!(f.step(1.0, -1.0), (0, 0));
        // A new precision starts clean; one that isn't offered is refused and changes nothing.
        f.step(98.0, 0.0);
        assert!(f.set_precision(10));
        assert_eq!((f.precision(), f.remainder()), (10, (0.0, 0.0)));
        f.step(5.0, 0.0);
        assert!(!f.set_precision(50));
        assert_eq!((f.precision(), f.remainder()), (10, (0.5, 0.0)));
    }

    #[test]
    fn a_restarted_script_starts_with_nothing_owed() {
        let _alone = alone();
        set_allowed(true);
        // No pixel is ever due here, so nothing reaches the real mouse.
        let code = "local x0 = GetMouseRemainder()\nMoveMouseRelative(40, 0)\nlocal x1 = GetMouseRemainder()\nOutputLogMessage(\"%d %.1f %.1f\\n\", GetMousePrecision(), x0, x1)\nwhile true do Sleep(5) end";
        let def = ScriptDef { name: "fine-restart".into(), code: code.into(), precision: 100, ..Default::default() };
        for _ in 0..2 {
            start(&def);
            std::thread::sleep(Duration::from_millis(150));
            // Both runs begin at nothing owed and end the same way: the first run's 0.4 is not carried over.
            assert_eq!(log("fine-restart"), vec!["100 0.0 0.4".to_string()]);
            stop("fine-restart");
            std::thread::sleep(Duration::from_millis(150));
        }
        // While a script isn't allowed to move the mouse, nothing is saved up for later.
        set_allowed(false);
        let code = "MoveMouseRelative(40, 40)\nlocal x, y = GetMouseRemainder()\nOutputLogMessage(\"%.1f %.1f\\n\", x, y)";
        start(&ScriptDef { name: "fine-paused".into(), code: code.into(), precision: 100, ..Default::default() });
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(log("fine-paused"), vec!["0.0 0.0".to_string()]);
        set_allowed(true);
    }

    #[test]
    fn scripts_can_set_their_own_precision() {
        let _alone = alone();
        set_allowed(false);
        let code = "OutputLogMessage(\"%d\\n\", GetMousePrecision())\nSetMousePrecision(1000)\nOutputLogMessage(\"%d\\n\", GetMousePrecision())\nSetMousePrecision(50)";
        start(&ScriptDef { name: "fine-set".into(), code: code.into(), ..Default::default() });
        std::thread::sleep(Duration::from_millis(150));
        let lines = log("fine-set");
        assert_eq!(&lines[..2], ["1".to_string(), "1000".to_string()]);
        assert!(lines[2].contains("SetMousePrecision takes 1, 10, 100 or 1000"), "{lines:?}");
        set_allowed(true);
    }

    #[test]
    fn script_runs_and_stops() {
        let _alone = alone();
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
