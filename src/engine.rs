//! Background mapping thread: polls controllers, applies the effective profile, injects input.
//! Runs independently of the window, so mapping keeps working while minimized to the tray.

use crate::mapping::{Mux, PadRuntime, PadSnapshot};
use crate::model::{Btn, Config, ControllerKind, MacroDef, Profile};
use gilrs::ev::AxisOrBtn;
use crate::output::WinSink;
use crate::platform;
use gilrs::{Axis, Button, EventType, Gamepad, GamepadId, Gilrs};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct PadStatus {
    pub id: usize,
    pub name: String,
    pub snap: PadSnapshot,
    pub set: usize,
    pub kind: ControllerKind,
    pub edge: bool,
    /// Raw codes of pressed buttons the controller library has no name for (used by "Learn").
    pub extra_pressed: Vec<u32>,
    /// Raw codes of every pressed button, named or not (used by Button setup).
    pub raw_pressed: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub pads: Vec<PadStatus>,
    pub effective_profile: String,
    pub auto_matched: Option<String>,
    pub recent_exes: Vec<String>,
    pub error: Option<String>,
    pub running: bool,
}

pub struct Shared {
    pub profiles: Mutex<BTreeMap<String, Arc<Profile>>>,
    pub config: Mutex<Config>,
    pub status: Mutex<Status>,
    pub stop: AtomicBool,
    pub macros: crate::output::MacroLib,
    /// Bumped whenever profiles or config change; the engine releases held outputs on change.
    pub generation: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn new(profiles: Vec<Profile>, config: Config, macros: Vec<crate::model::MacroDef>) -> Arc<Self> {
        let map = profiles.into_iter().map(|p| (p.name.clone(), Arc::new(p))).collect();
        Arc::new(Self {
            macros: Arc::new(Mutex::new(macros)),
            profiles: Mutex::new(map),
            config: Mutex::new(config),
            status: Mutex::new(Status::default()),
            stop: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        })
    }

    pub fn put_profile(&self, p: Profile) {
        lock(&self.profiles).insert(p.name.clone(), Arc::new(p));
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn remove_profile(&self, name: &str) {
        lock(&self.profiles).remove(name);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_config(&self, c: Config) {
        *lock(&self.config) = c;
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn config(&self) -> Config {
        lock(&self.config).clone()
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }
}

fn gilrs_button(b: Btn) -> Option<Button> {
    Some(match b {
        Btn::A => Button::South,
        Btn::B => Button::East,
        Btn::X => Button::West,
        Btn::Y => Button::North,
        Btn::LB => Button::LeftTrigger,
        Btn::RB => Button::RightTrigger,
        Btn::Back => Button::Select,
        Btn::Start => Button::Start,
        Btn::Guide => Button::Mode,
        Btn::LStick => Button::LeftThumb,
        Btn::RStick => Button::RightThumb,
        Btn::DUp => Button::DPadUp,
        Btn::DDown => Button::DPadDown,
        Btn::DLeft => Button::DPadLeft,
        Btn::DRight => Button::DPadRight,
        Btn::Touchpad | Btn::Misc1 => return None,
    })
}

fn is_unnamed(gp: &Gamepad<'_>, code: gilrs::ev::Code) -> bool {
    matches!(gp.axis_or_btn_name(code), None | Some(AxisOrBtn::Btn(Button::Unknown)))
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
}

/// Drains pending events and returns the first connected controller's state (used by the overlay process).
pub fn read_first_pad(gilrs: &mut Gilrs, config: &Config) -> Option<(PadSnapshot, ControllerKind, bool)> {
    while gilrs.next_event().is_some() {}
    let id = gilrs.gamepads().map(|(id, _)| id).next()?;
    let gp = gilrs.gamepad(id);
    let (mut extra, mut raw) = (Vec::new(), Vec::new());
    let snap = read_pad(&gp, config, &mut extra, &mut raw);
    Some((snap, ControllerKind::detect(gp.vendor_id(), gp.product_id(), gp.name()), ControllerKind::is_edge(gp.vendor_id(), gp.product_id(), gp.name())))
}

/// Config key for a button's recorded raw code (from Button setup or Learn).
pub fn code_key(b: Btn) -> String {
    format!("{b:?}")
}

fn read_pad(gp: &Gamepad<'_>, config: &Config, extra_pressed: &mut Vec<u32>, raw_pressed: &mut Vec<u32>) -> PadSnapshot {
    let mut s = PadSnapshot::default();
    extra_pressed.clear();
    raw_pressed.clear();
    for (code, data) in gp.state().buttons() {
        if data.is_pressed() {
            raw_pressed.push(code.into_u32());
            if is_unnamed(gp, code) {
                extra_pressed.push(code.into_u32());
            }
        }
    }
    extra_pressed.truncate(16);
    raw_pressed.truncate(32);
    for (i, b) in Btn::ALL.into_iter().enumerate() {
        // A code recorded by Button setup wins over the library's own mapping.
        s.buttons[i] = match (config.extra_codes.get(&code_key(b)), gilrs_button(b)) {
            (Some(code), _) => raw_pressed.contains(code),
            (None, Some(gb)) => gp.is_pressed(gb),
            (None, None) => false,
        };
    }
    for (i, b) in [Button::LeftTrigger2, Button::RightTrigger2].into_iter().enumerate() {
        let v = gp.button_data(b).map(|d| d.value()).unwrap_or(0.0);
        let v = if gp.is_pressed(b) && v <= 0.0 { 1.0 } else { v };
        s.triggers[i] = finite(v).max(0.0);
    }
    s.sticks[0] = [finite(gp.value(Axis::LeftStickX)), finite(gp.value(Axis::LeftStickY))];
    s.sticks[1] = [finite(gp.value(Axis::RightStickX)), finite(gp.value(Axis::RightStickY))];
    s
}

/// Opens the controller backend. Raw mode turns off its dead zone and jitter filters (the d-pad
/// conversion is still applied by hand in `next_event`).
fn open_gilrs(shared: &Shared, raw: bool) -> Option<Gilrs> {
    let built = gilrs::GilrsBuilder::new().with_default_filters(!raw).set_update_state(!raw).build();
    match built {
        Ok(g) => Some(g),
        Err(gilrs::Error::NotImplemented(g)) => Some(g),
        Err(e) => {
            lock(&shared.status).error = Some(format!("Controller backend failed to start: {e}"));
            None
        }
    }
}

/// Short rumble when a stick crosses its outer ring. Controllers without rumble support ignore it.
fn pulse_rumble(gilrs: &mut Gilrs, id: GamepadId, strength: f32) {
    use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
    let magnitude = (strength.clamp(0.0, 1.0) * u16::MAX as f32) as u16;
    let effect = EffectBuilder::new()
        .add_effect(BaseEffect {
            kind: BaseEffectType::Strong { magnitude },
            scheduling: Replay { play_for: Ticks::from_ms(70), ..Default::default() },
            envelope: Default::default(),
        })
        .gamepads(&[id])
        .finish(gilrs);
    if let Ok(e) = effect {
        let _ = e.play();
        // Dropping the effect stops it, so keep it alive until it has played.
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            drop(e);
        });
    }
}

fn next_event(gilrs: &mut Gilrs, raw: bool) -> Option<gilrs::Event> {
    use gilrs::ev::filter::{Filter, axis_dpad_to_button};
    if !raw {
        return gilrs.next_event();
    }
    loop {
        let ev = gilrs.next_event();
        let filtered = ev.filter_ev(&axis_dpad_to_button, gilrs);
        match filtered {
            Some(e) if e.is_dropped() => continue,
            Some(e) => {
                gilrs.update(&e);
                return Some(e);
            }
            None => return None,
        }
    }
}

pub fn spawn(shared: Arc<Shared>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().name("padloom-engine".into()).spawn(move || run(shared)).expect("spawn engine thread")
}

fn run(shared: Arc<Shared>) {
    let mut raw = shared.config().raw_sticks;
    let Some(mut gilrs) = open_gilrs(&shared, raw) else { return };

    let mut mux = Mux::new(WinSink { macros: shared.macros.clone() });
    let mut pads: HashMap<GamepadId, PadRuntime> = HashMap::new();
    let mut last_gen = u64::MAX;
    let mut last_profile = String::new();
    let mut last_enabled = true;
    let mut config = shared.config();
    let mut fg_check = Instant::now() - Duration::from_secs(1);
    let mut publish = Instant::now();
    let mut auto_matched: Option<String> = None;
    let mut recent: VecDeque<String> = VecDeque::new();
    let start = Instant::now();
    let mut last = Instant::now();
    // Keyboard/mouse hotkeys for saved macros: previous key state, and macros currently playing.
    let mut hot_prev: HashMap<String, bool> = HashMap::new();
    let mut hot_enabled = true;
    let mut fg_padloom = false;

    lock(&shared.status).running = true;

    while !shared.stop.load(Ordering::Relaxed) {
        while let Some(ev) = next_event(&mut gilrs, raw) {
            if let EventType::Disconnected = ev.event {
                if let Some(mut rt) = pads.remove(&ev.id) {
                    rt.release_all(&mut mux);
                }
            }
        }

        let now_i = Instant::now();
        let dt = now_i.duration_since(last).as_secs_f32().clamp(0.0, 0.1);
        last = now_i;
        let now = now_i.duration_since(start).as_secs_f64();

        let gen_now = shared.generation.load(Ordering::Relaxed);
        if gen_now != last_gen {
            config = shared.config();
            if config.raw_sticks != raw {
                // Reopen the controller backend with or without its stick filtering.
                for rt in pads.values_mut() {
                    rt.release_all(&mut mux);
                }
                pads.clear();
                drop(gilrs);
                raw = config.raw_sticks;
                match open_gilrs(&shared, raw) {
                    Some(g) => gilrs = g,
                    None => return,
                }
            }
            crate::output::set_limits(config.macro_max_passes, config.macro_max_secs);
        }

        if now_i.duration_since(fg_check) >= Duration::from_millis(300) {
            fg_check = now_i;
            let fg = platform::foreground_exe();
            // Don't fire hotkeys while Padloom itself is in front (e.g. while choosing the hotkey).
            fg_padloom = fg.as_deref() == Some("padloom.exe");
            if let Some(exe) = &fg {
                if recent.front() != Some(exe) {
                    recent.retain(|e| e != exe);
                    recent.push_front(exe.clone());
                    recent.truncate(12);
                }
            }
            auto_matched = None;
            if config.auto_switch {
                if let Some(exe) = &fg {
                    auto_matched = config
                        .rules
                        .iter()
                        .find(|r| r.exe.trim().eq_ignore_ascii_case(exe))
                        .map(|r| r.profile.clone());
                }
            }
        }

        if config.enabled != hot_enabled {
            hot_enabled = config.enabled;
            if !hot_enabled {
                crate::output::cancel_all();
            }
        }
        if config.enabled {
            let hot: Vec<MacroDef> = lock(&shared.macros).iter().filter(|m| m.hotkey.is_some()).cloned().collect();
            for m in hot {
                let Some(vk) = m.hotkey else { continue };
                let down = platform::key_is_down(vk);
                // First sighting never fires, so a key already held when the hotkey is set doesn't trigger.
                let was = hot_prev.insert(m.name.clone(), down).unwrap_or(down);
                if down && !was && !fg_padloom {
                    crate::output::trigger(m);
                } else if !down && was {
                    crate::output::release(&m.name);
                }
            }
        }

        let profile: Option<Arc<Profile>> = {
            let map = lock(&shared.profiles);
            auto_matched
                .as_ref()
                .and_then(|n| map.get(n))
                .or_else(|| map.get(&config.active_profile))
                .or_else(|| map.values().next())
                .cloned()
        };
        let pname = profile.as_ref().map(|p| p.name.clone()).unwrap_or_default();

        if gen_now != last_gen || pname != last_profile || config.enabled != last_enabled {
            for rt in pads.values_mut() {
                rt.release_all(&mut mux);
            }
            if pname != last_profile {
                for rt in pads.values_mut() {
                    *rt = PadRuntime::default();
                }
            }
            mux.release_all();
            last_gen = gen_now;
            last_profile = pname.clone();
            last_enabled = config.enabled;
        }

        let mut statuses = Vec::new();
        let connected: Vec<GamepadId> = gilrs.gamepads().map(|(id, _)| id).collect();
        for id in connected {
            let gp = gilrs.gamepad(id);
            let mut extra_pressed = Vec::new();
            let mut raw_pressed = Vec::new();
            let snap = read_pad(&gp, &config, &mut extra_pressed, &mut raw_pressed);
            let name = gp.name().to_string();
            let kind = ControllerKind::detect(gp.vendor_id(), gp.product_id(), &name);
            let edge = kind == ControllerKind::PlayStation && ControllerKind::is_edge(gp.vendor_id(), gp.product_id(), &name);
            let rt = pads.entry(id).or_default();
            rt.raw_sticks = raw;
            if let Some(strength) = rt.rumble.take() {
                pulse_rumble(&mut gilrs, id, strength);
            }
            if config.enabled {
                if let Some(p) = &profile {
                    rt.tick(&snap, p, now, dt, &mut mux);
                }
            }
            statuses.push(PadStatus { id: usize::from(id), name, snap, set: rt.current_set(), kind, edge, extra_pressed, raw_pressed });
        }
        if let Some(p) = &profile {
            mux.tick_wheel(dt, p.wheel_rate);
        }

        if now_i.duration_since(publish) >= Duration::from_millis(15) {
            publish = now_i;
            let mut st = lock(&shared.status);
            st.pads = statuses;
            st.effective_profile = pname;
            st.auto_matched = auto_matched.clone();
            st.recent_exes = recent.iter().cloned().collect();
        }

        let period = Duration::from_secs_f64(1.0 / config.poll_hz.clamp(60, 1000) as f64);
        let spent = Instant::now().duration_since(now_i);
        if spent < period {
            std::thread::sleep(period - spent);
        }
    }

    for rt in pads.values_mut() {
        rt.release_all(&mut mux);
    }
    mux.release_all();
    lock(&shared.status).running = false;
}
