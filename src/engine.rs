//! Background mapping thread: polls controllers, applies the effective profile, injects input.
//! Runs independently of the window, so mapping keeps working while minimized to the tray.

use crate::haptics::{self, Motors};
use crate::hidpad::{DirectPads, SONY};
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

/// A controller, by where Padloom reads it from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PadId {
    /// Listed by Windows.
    Lib(GamepadId),
    /// Read straight from its HID reports.
    Direct(usize),
}

#[derive(Clone, Debug)]
pub struct PadStatus {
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
    /// The set the keyboard and mouse are on.
    pub kbm_set: usize,
    /// Games seen in front since Padloom started, newest first: program and name.
    pub games: Vec<(String, String)>,
    /// Virtual controller state, shown in Settings.
    pub virt: VirtState,
    /// Whether the real controllers are hidden from games (via HidHide).
    pub hide: crate::hidhide::HideState,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum VirtState {
    #[default]
    Off,
    /// The ViGEmBus driver isn't installed (or couldn't be reached).
    NoDriver,
    /// Running with this many virtual controllers.
    On(usize),
}

pub struct Shared {
    pub profiles: Mutex<BTreeMap<String, Arc<Profile>>>,
    pub config: Mutex<Config>,
    pub status: Mutex<Status>,
    pub stop: AtomicBool,
    pub macros: crate::output::MacroLib,
    /// Set by Settings to play a short test vibration.
    pub test_vibration: AtomicBool,
    /// Bumped whenever profiles or config change; the engine releases held outputs on change.
    pub generation: AtomicU64,
    /// Set by clicking a set number: every controller switches to it. u8::MAX = nothing asked.
    pub switch_set: std::sync::atomic::AtomicU8,
    /// The same for the keyboard and mouse, which keep their own set.
    pub switch_kbm_set: std::sync::atomic::AtomicU8,
    /// Rebinds paused by the pause key: the controller's, and the keyboard and mouse's.
    pub paused: [AtomicBool; 2],
    /// Switch keys pressed since the window last looked: "Set 1 · A: turbo on".
    pub switch_notes: Mutex<Vec<String>>,
}

/// What one row of sets remembers between looks.
#[derive(Default)]
pub struct RowState {
    cycle_was: Option<bool>,
    pause_was: Option<bool>,
    /// The game whose set is on, and the set to go back to.
    game: Option<(String, u8)>,
    front: Option<String>,
    was_paused: bool,
}

/// What a row of sets should do this tick.
#[derive(Default, PartialEq, Debug)]
pub struct RowAct {
    pub switch: Option<u8>,
    pub toggle_pause: bool,
    /// Let go of everything held, toggled or on turbo.
    pub release: bool,
}

impl crate::model::RowCfg {
    /// `quiet` is Padloom itself being in front; `active` is mapping being on.
    #[allow(clippy::too_many_arguments)]
    pub fn decide(&self, inp: &crate::scripts::Inputs, quiet: bool, active: bool, current: usize, count: usize, front: Option<&str>, front_changed: bool, st: &mut RowState) -> RowAct {
        let mut act = RowAct::default();
        // A different app in front: let go, and back to the first set, if asked.
        if front_changed && front.is_some_and(|f| !f.eq_ignore_ascii_case("padloom.exe")) {
            act.release = self.release_on_tab_out;
            if self.first_on_tab_out {
                act.switch = Some(0);
                st.game = None;
            }
        }
        // A game with its own set wins over going back to the first.
        if let Some(set) = self.game_switch(front, act.switch.map_or(current, usize::from), &mut st.game) {
            act.switch = Some(set);
        }
        match &self.cycle {
            Some(hk) if crate::scripts::just_pressed(hk, inp, quiet || !active, &mut st.cycle_was) => act.switch = Some(((current + 1) % count.max(1)) as u8),
            Some(_) => {}
            None => st.cycle_was = None,
        }
        match &self.pause {
            Some(hk) => act.toggle_pause = crate::scripts::just_pressed(hk, inp, quiet, &mut st.pause_was),
            None => st.pause_was = None,
        }
        act
    }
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
            test_vibration: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            switch_set: std::sync::atomic::AtomicU8::new(u8::MAX),
            switch_kbm_set: std::sync::atomic::AtomicU8::new(u8::MAX),
            paused: [AtomicBool::new(false), AtomicBool::new(false)],
            switch_notes: Mutex::new(Vec::new()),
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

/// One controller's input this tick, wherever it was read from.
/// The stand-in controller that keys press when no real controller is connected.
const KEY_PAD: PadId = PadId::Direct(usize::MAX);

struct PadInput {
    id: PadId,
    name: String,
    vendor: Option<u16>,
    product: Option<u16>,
    snap: PadSnapshot,
    extra_pressed: Vec<u32>,
    raw_pressed: Vec<u32>,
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

/// Is this controller being used: a button or trigger held, or a stick pushed well off centre?
pub fn in_use(s: &PadSnapshot) -> bool {
    s.buttons.iter().any(|b| *b) || s.triggers.iter().any(|t| *t > 0.3) || s.sticks.iter().any(|[x, y]| x.hypot(*y) > 0.5)
}

/// Is a real controller being used right now (overlay process)? Padloom's own virtual controllers
/// don't count, so a key bound to a controller button is not controller use.
pub fn real_pad_in_use(gilrs: &Gilrs, config: &Config) -> bool {
    gilrs.gamepads().any(|(_, gp)| {
        let id = (gp.vendor_id(), gp.product_id());
        let ours = id == (Some(VIRT_ID.vendor), Some(VIRT_ID.product)) || (config.virtual_pad && config.virtual_ps4 && id == (Some(DS4_ID.vendor), Some(DS4_ID.product)));
        let (mut extra, mut raw) = (Vec::new(), Vec::new());
        !ours && in_use(&read_pad(&gp, config, &mut extra, &mut raw))
    })
}

/// Windows doesn't pass on the PS button or the touchpad click of Padloom's virtual PS4 controller,
/// so when that is the controller being shown, those two are taken from the real controllers
/// behind it: `direct` and any other controller listed (overlay process).
pub fn fill_virtual_ps4(gilrs: &Gilrs, config: &Config, direct: Option<&PadSnapshot>, shown: &mut PadSnapshot) {
    let ours = |gp: &Gamepad<'_>| (gp.vendor_id(), gp.product_id()) == (Some(DS4_ID.vendor), Some(DS4_ID.product));
    if !(config.virtual_pad && config.virtual_ps4) || !gilrs.gamepads().next().is_some_and(|(_, gp)| ours(&gp)) {
        return;
    }
    let (mut extra, mut raw) = (Vec::new(), Vec::new());
    let real: Vec<PadSnapshot> = gilrs.gamepads().filter(|(_, gp)| !ours(gp) && gp.vendor_id() != Some(VIRT_ID.vendor)).map(|(_, gp)| read_pad(&gp, config, &mut extra, &mut raw)).chain(direct.cloned()).collect();
    merge_specials(shown, &real);
}

/// Lights the PS button and the touchpad on `shown` when any of `real` has them pressed.
fn merge_specials(shown: &mut PadSnapshot, real: &[PadSnapshot]) {
    for b in [Btn::Guide, Btn::Touchpad] {
        shown.buttons[b.index()] |= real.iter().any(|s| s.buttons[b.index()]);
    }
}

/// The first PlayStation controller Windows doesn't list (overlay process).
pub fn read_first_direct(gilrs: Option<&Gilrs>, direct: &DirectPads, config: &Config) -> Option<(PadSnapshot, ControllerKind, bool)> {
    let covered = gilrs.into_iter().flat_map(|g| g.gamepads()).filter(|(_, gp)| gp.vendor_id() == Some(SONY)).filter_map(|(_, gp)| gp.product_id()).collect();
    let p = direct.pads(covered).into_iter().next()?;
    let (v, id) = (Some(SONY), Some(p.product));
    Some((p.input.snapshot(config), ControllerKind::detect(v, id, p.name), ControllerKind::is_edge(v, id, p.name)))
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
    let sony = crate::hidpad::has_default_codes(gp.vendor_id(), gp.product_id());
    for (i, b) in Btn::ALL.into_iter().enumerate() {
        // A code recorded by Button setup wins over the library's own mapping.
        s.buttons[i] = match (config.extra_codes.get(&code_key(b)), gilrs_button(b)) {
            (Some(code), _) => raw_pressed.contains(code),
            // A PlayStation controller's buttons are at known places: the ones Button setup
            // learns from it. So it works without being set up, touchpad click and mute included
            // (and Padloom's own virtual PS4 controller the same). The d-pad counts either way.
            (None, named) if sony => {
                let dpad = matches!(b, Btn::DUp | Btn::DDown | Btn::DLeft | Btn::DRight);
                crate::hidpad::default_code(b).is_some_and(|code| raw_pressed.contains(&code)) || (dpad && named.is_some_and(|gb| gp.is_pressed(gb)))
            }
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

/// Padloom's virtual Xbox controllers report this ID, so Padloom can ignore them as input.
const VIRT_ID: vigem_client::TargetId = vigem_client::TargetId { vendor: 0x1209, product: 0x504C };
/// Virtual PS4 controllers must look like a real DualShock 4 for games to show PlayStation prompts.
const DS4_ID: vigem_client::TargetId = vigem_client::TargetId { vendor: 0x054C, product: 0x05C4 };

fn pressed(s: &PadSnapshot, b: Btn) -> bool {
    Btn::ALL.iter().position(|x| *x == b).is_some_and(|i| s.buttons[i])
}

fn to_xgamepad(s: &PadSnapshot) -> vigem_client::XGamepad {
    use vigem_client::XButtons as X;
    let map = [
        (Btn::A, X::A), (Btn::B, X::B), (Btn::X, X::X), (Btn::Y, X::Y), (Btn::LB, X::LB), (Btn::RB, X::RB),
        (Btn::Back, X::BACK), (Btn::Start, X::START), (Btn::Guide, X::GUIDE), (Btn::LStick, X::LTHUMB),
        (Btn::RStick, X::RTHUMB), (Btn::DUp, X::UP), (Btn::DDown, X::DOWN), (Btn::DLeft, X::LEFT), (Btn::DRight, X::RIGHT),
    ];
    let mut raw = 0u16;
    for (b, bit) in map {
        if pressed(s, b) {
            raw |= bit;
        }
    }
    let axis = |v: f32| (finite(v) * 32767.0) as i16;
    let trig = |v: f32| (finite(v).max(0.0) * 255.0) as u8;
    vigem_client::XGamepad {
        buttons: vigem_client::XButtons { raw },
        left_trigger: trig(s.triggers[0]),
        right_trigger: trig(s.triggers[1]),
        thumb_lx: axis(s.sticks[0][0]),
        thumb_ly: axis(s.sticks[0][1]),
        thumb_rx: axis(s.sticks[1][0]),
        thumb_ry: axis(s.sticks[1][1]),
    }
}

/// DualShock 4 report: the low nibble of `buttons` is the d-pad hat (8 = centred), then
/// Square, Cross, Circle, Triangle, L1, R1, L2, R2, Share, Options, L3, R3. Stick Y is 0 at the top.
fn to_ds4(s: &PadSnapshot) -> vigem_client::DS4Report {
    let (u, d, l, r) = (pressed(s, Btn::DUp), pressed(s, Btn::DDown), pressed(s, Btn::DLeft), pressed(s, Btn::DRight));
    let hat: u16 = match (u && !d, d && !u, r && !l, l && !r) {
        (true, _, false, false) => 0,
        (true, _, true, _) => 1,
        (false, false, true, _) => 2,
        (_, true, true, _) => 3,
        (_, true, false, false) => 4,
        (_, true, _, true) => 5,
        (false, false, _, true) => 6,
        (true, _, _, true) => 7,
        _ => 8,
    };
    let map = [
        (Btn::X, 4), (Btn::A, 5), (Btn::B, 6), (Btn::Y, 7), (Btn::LB, 8), (Btn::RB, 9),
        (Btn::Back, 12), (Btn::Start, 13), (Btn::LStick, 14), (Btn::RStick, 15),
    ];
    let mut buttons = hat;
    for (b, bit) in map {
        if pressed(s, b) {
            buttons |= 1 << bit;
        }
    }
    let trig = |v: f32| (finite(v).max(0.0) * 255.0) as u8;
    let (tl, tr) = (trig(s.triggers[0]), trig(s.triggers[1]));
    if tl > 0 {
        buttons |= 1 << 10;
    }
    if tr > 0 {
        buttons |= 1 << 11;
    }
    let special = pressed(s, Btn::Guide) as u8 | (pressed(s, Btn::Touchpad) as u8) << 1;
    let axis = |v: f32| ((finite(v) + 1.0) * 127.5).round().clamp(0.0, 255.0) as u8;
    vigem_client::DS4Report {
        thumb_lx: axis(s.sticks[0][0]),
        thumb_ly: axis(-s.sticks[0][1]),
        thumb_rx: axis(s.sticks[1][0]),
        thumb_ry: axis(-s.sticks[1][1]),
        buttons,
        special,
        trigger_l: tl,
        trigger_r: tr,
    }
}

type Cl = Arc<vigem_client::Client>;

enum VPad {
    Xbox(vigem_client::Xbox360Wired<Cl>),
    Ps4(vigem_client::DualShock4Wired<Cl>),
}

impl VPad {
    fn update(&mut self, s: &PadSnapshot) {
        let _ = match self {
            VPad::Xbox(p) => p.update(&to_xgamepad(s)),
            VPad::Ps4(p) => p.update(&to_ds4(s)),
        };
    }
    /// The driver's number for this pad. The library only shows it in its debug output.
    fn serial(&self) -> Option<u32> {
        let text = match self {
            VPad::Xbox(p) => format!("{p:?}"),
            VPad::Ps4(p) => format!("{p:?}"),
        };
        let (_, after) = text.split_once("serial_no: ")?;
        after.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
    }
    fn unplug(&mut self) {
        let _ = match self {
            VPad::Xbox(p) => p.unplug(),
            VPad::Ps4(p) => p.unplug(),
        };
    }
}

/// Owns the connection to the ViGEmBus driver and one virtual pad per real controller.
#[derive(Default)]
struct Virtual {
    client: Option<Cl>,
    failed: bool,
    pads: HashMap<PadId, VPad>,
    /// Vibration games send to each pad.
    feedback: HashMap<PadId, haptics::Feedback>,
    /// Controller-library IDs that are really our own virtual PS4 pads (they can't be told apart by ID).
    own: std::collections::HashSet<GamepadId>,
    /// Virtual PS4 pads plugged in whose controller-library ID hasn't been seen yet, with when.
    ps4_pending: Vec<Instant>,
}

impl Virtual {
    fn state(&self, on: bool) -> VirtState {
        match (on, self.failed) {
            (false, _) => VirtState::Off,
            (true, true) => VirtState::NoDriver,
            (true, false) => VirtState::On(self.pads.len()),
        }
    }

    /// True if this connected controller is one of Padloom's own virtual pads.
    fn is_own(&mut self, id: GamepadId, gp: &Gamepad<'_>, known: bool) -> bool {
        let (v, p) = (gp.vendor_id(), gp.product_id());
        if v == Some(VIRT_ID.vendor) && p == Some(VIRT_ID.product) {
            return true;
        }
        if self.own.contains(&id) {
            return true;
        }
        // A new DualShock 4 that appears just after we plugged one in is ours.
        self.ps4_pending.retain(|t| t.elapsed() < Duration::from_secs(3));
        if !known && v == Some(DS4_ID.vendor) && p == Some(DS4_ID.product) && !self.ps4_pending.is_empty() {
            self.ps4_pending.remove(0);
            self.own.insert(id);
            return true;
        }
        false
    }

    fn send(&mut self, id: PadId, ps4: bool, s: &PadSnapshot) {
        if self.failed {
            return;
        }
        // Switching between Xbox and PS4 output replaces the pad.
        if self.pads.get(&id).is_some_and(|p| matches!(p, VPad::Ps4(_)) != ps4) {
            self.remove(id);
        }
        if self.client.is_none() {
            match vigem_client::Client::connect() {
                Ok(c) => self.client = Some(Arc::new(c)),
                Err(_) => {
                    self.failed = true;
                    return;
                }
            }
        }
        if !self.pads.contains_key(&id) {
            let Some(c) = &self.client else { return };
            let pad = if ps4 {
                let mut p = vigem_client::DualShock4Wired::new(c.clone(), DS4_ID);
                let ok = p.plugin().is_ok() && p.wait_ready().is_ok();
                self.ps4_pending.push(Instant::now());
                ok.then_some(VPad::Ps4(p))
            } else {
                let mut p = vigem_client::Xbox360Wired::new(c.clone(), VIRT_ID);
                (p.plugin().is_ok() && p.wait_ready().is_ok()).then_some(VPad::Xbox(p))
            };
            match pad {
                Some(p) => {
                    if let Some(serial) = p.serial() {
                        self.feedback.insert(id, haptics::listen(serial, ps4));
                    }
                    self.pads.insert(id, p);
                }
                None => {
                    self.failed = true;
                    return;
                }
            }
        }
        if let Some(p) = self.pads.get_mut(&id) {
            p.update(s);
        }
    }

    fn remove(&mut self, id: PadId) {
        if let Some(mut p) = self.pads.remove(&id) {
            p.unplug();
        }
        self.feedback.remove(&id);
        if let PadId::Lib(id) = id {
            self.own.remove(&id);
        }
    }

    fn clear(&mut self) {
        for (_, mut p) in self.pads.drain() {
            p.unplug();
        }
        self.feedback.clear();
        self.client = None;
        self.failed = false;
        self.ps4_pending.clear();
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

/// When the turn after the one due at `due` is due, and how long until then. Turns keep to a
/// schedule, so the time each takes, and sleeping a little too long, don't add up. One that is late
/// starts the schedule over instead of being caught up with.
fn next_turn(due: Instant, period: Duration, now: Instant) -> (Instant, Duration) {
    let due = (due + period).max(now);
    (due, due - now)
}

pub fn spawn(shared: Arc<Shared>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().name("padloom-engine".into()).spawn(move || run(shared)).expect("spawn engine thread")
}

fn run(shared: Arc<Shared>) {
    let mut raw = shared.config().raw_sticks;
    let Some(mut gilrs) = open_gilrs(&shared, raw) else { return };

    let mut mux = Mux::new(WinSink { macros: shared.macros.clone(), profile: None });
    let mut pads: HashMap<PadId, PadRuntime> = HashMap::new();
    let direct = DirectPads::start();
    crate::mutelight::start();
    let mut haptic_out = haptics::Writer::start();
    let mut test_until: Option<Instant> = None;
    // Stick buzzes in progress on PlayStation controllers.
    let mut buzzes: HashMap<PadId, (Motors, Instant)> = HashMap::new();
    let mut last_gen = u64::MAX;
    let mut last_profile = String::new();
    let mut last_enabled = true;
    let mut config = shared.config();
    let mut fg_check = Instant::now() - Duration::from_secs(1);
    let mut publish = Instant::now();
    let mut auto_matched: Option<String> = None;
    // The profile a rebind asked for while an auto-switch rule was in charge, and whether one was
    // asked for just now: what is held then does nothing in it until it is let go of.
    let mut picked: Option<(String, Option<String>)> = None;
    let mut asked = false;
    let mut recent: VecDeque<String> = VecDeque::new();
    let start = Instant::now();
    let mut last = Instant::now();
    // Keyboard/mouse hotkeys for saved macros: previous key state, and macros currently playing.
    let mut hot_prev: HashMap<String, bool> = HashMap::new();
    // Whether the set cycle key was down on the last look.
    let mut rows: [RowState; 2] = Default::default();
    let mut board_was: Option<bool> = None;
    // Rebinds and turbo switched by their own keys, and the controller as last seen (for a
    // switch key that is a controller button).
    let mut switches = crate::switches::Switches::default();
    let mut prev_snap: Option<PadSnapshot> = None;
    // The app in front, as last looked up.
    let mut front_exe: Option<String> = None;
    let mut games: Vec<(String, String)> = Vec::new();
    let mut hot_enabled = true;
    let mut fg_padloom = false;
    let mut fg_hand = false;
    // When one of Padloom's own windows was last in front.
    let mut fg_ours: Option<Instant> = None;
    let mut fg_game = false;
    let mut virt = Virtual::default();
    let mut kbm = crate::mapping::KbmRuntime::default();
    let mut hider = crate::hidhide::Hider::default();
    // The set last named on screen.
    let mut shown_set: Option<usize> = None;
    let mut clip_score_on = false;
    let mut low = false;
    let mut low_checked = Instant::now();
    crate::hidhide::cleanup_stale();

    lock(&shared.status).running = true;

    let mut due = Instant::now();
    while !shared.stop.load(Ordering::Relaxed) {
        while let Some(ev) = next_event(&mut gilrs, raw) {
            if let EventType::Disconnected = ev.event {
                if let Some(mut rt) = pads.remove(&PadId::Lib(ev.id)) {
                    rt.release_all(&mut mux);
                }
                virt.remove(PadId::Lib(ev.id));
            }
        }

        let now_i = Instant::now();
        let dt = now_i.duration_since(last).as_secs_f32().clamp(0.0, 0.1);
        last = now_i;
        let now = now_i.duration_since(start).as_secs_f64();

        // Something dragged or a key pressed over the game changes settings too.
        let mut mine = None;
        if crate::siege::waiting() {
            let mut c = shared.config();
            if crate::siege::changes(&mut c.siege) {
                mine = Some(c);
            }
        }
        if let Some(c) = mine {
            let _ = crate::storage::save_config(&c);
            shared.set_config(c);
        }
        let gen_now = shared.generation.load(Ordering::Relaxed);
        if gen_now != last_gen {
            let was_virtual = config.virtual_pad;
            config = shared.config();
            if was_virtual != config.virtual_pad || !config.virtual_pad || virt.failed {
                // Turning it off unplugs the pads; any settings change retries a driver that failed.
                virt.clear();
            }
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

        // A key let go of with one of Padloom's windows in front may not have been heard: also of the
        // application overlay, which was opened from the scoreboard with that one's key held down.
        // Looked at on every pass, and a moment longer than it is in front, for one let go of just
        // as it goes.
        if platform::foreground_is_ours() {
            fg_ours = Some(now_i);
        }
        let ours = fg_ours.is_some_and(|t| now_i.duration_since(t) < Duration::from_millis(100));
        crate::kbm::catch_up(ours || fg_padloom, fg_padloom && !fg_hand || crate::siege::app::in_front(), platform::key_is_down);
        // At once when the mouse is taken or given back, for what waits in between is needed then.
        if now_i.duration_since(fg_check) >= Duration::from_millis(300) || crate::siege::hand::in_front() != fg_hand {
            fg_check = now_i;
            // With the mouse on a panel over the game the player is still in the game: the profile and
            // the set of buttons stay. Only what the mouse and the keys do in the game waits.
            fg_hand = crate::siege::hand::in_front();
            let fg = if fg_hand { front_exe.clone() } else { platform::foreground_exe() };
            front_exe = fg.clone();
            if fg_game {
                if let Some(game) = platform::foreground_game() {
                    if games.first() != Some(&game) {
                        games.retain(|g| g.0 != game.0);
                        games.insert(0, game);
                        games.truncate(24);
                    }
                }
            }
            // Don't fire hotkeys while Padloom itself is in front (e.g. while choosing the hotkey).
            fg_padloom = fg_hand || fg.as_deref() == Some("padloom.exe");
            fg_game = platform::foreground_is_game();
            crate::siege::keys::look(&config.siege, crate::fights::siege_in_front());
            if fg_game {
                crate::kbm::GAME_ADMIN.store(platform::foreground_blocks_kbm(), std::sync::atomic::Ordering::Relaxed);
            }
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

        // "Only in games": rebinding pauses whenever something other than a game is in front.
        let active = config.enabled && (!config.only_in_game || fg_game);
        if !config.enabled {
            crate::osk::shut();
        }
        crate::scripts::set_allowed(active);
        if active != hot_enabled {
            hot_enabled = active;
            if !hot_enabled {
                crate::output::cancel_all();
            }
        }
        if active {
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

        // One picked in a game stays until the rule is over or another one's turn comes.
        picked = picked.filter(|p| p.1 == auto_matched);
        let profile: Option<Arc<Profile>> = {
            let map = lock(&shared.profiles);
            picked
                .as_ref()
                .map(|p| &p.0)
                .filter(|n| map.contains_key(*n))
                .or(auto_matched.as_ref())
                .and_then(|n| map.get(n))
                .or_else(|| map.get(&config.active_profile))
                .or_else(|| map.values().next())
                .cloned()
        };
        // Switch keys: a rebind that is switched off is left out of the profile mapped with.
        let profile = {
            if switches.any() {
                crate::kbm::observe();
            }
            // Clips: the recorder is told the settings, and its keys are looked at.
            crate::clips::sync(&config.clips);
            let clip_keys = crate::clips::has_keys(&config.clips);
            let siege_keys = crate::siege::keys::wanted(&config.siege);
            if clip_keys || siege_keys {
                crate::kbm::observe();
            }
            let key = |vk: u16| crate::kbm::pressed(vk) || platform::key_is_down(vk);
            let inp = crate::scripts::Inputs { key: &key, pad: prev_snap };
            if clip_keys {
                crate::clips::poll_keys(&config.clips, &inp, fg_padloom && !fg_hand);
            }
            if siege_keys {
                // In Padloom's own window a key is being chosen, or something written.
                crate::siege::keys::poll(&config.siege, &inp, fg_padloom && !fg_hand && !crate::siege::show::app_open());
            } else {
                crate::kbm::keep(0);
            }
            if config.clips.on_score || clip_score_on {
                clip_score_on = config.clips.on_score;
                crate::clips::watch_score(&config.clips, crate::livescore::score());
            }
            let (switched, flips) = switches.apply(profile, &inp, fg_padloom || !active);
            if !flips.is_empty() {
                // Nothing a switched rebind was holding stays held.
                for rt in pads.values_mut() {
                    rt.release_all(&mut mux);
                }
                kbm.release_all(&mut mux);
                lock(&shared.switch_notes).extend(flips.iter().map(|f| f.label()));
            }
            switched
        };
        let pname = profile.as_ref().map(|p| p.name.clone()).unwrap_or_default();

        if gen_now != last_gen || pname != last_profile || active != last_enabled {
            // Seen before everything is let go of, which forgets what is down.
            let mut held = (kbm.kept(), pads.iter().map(|(id, rt)| (id.clone(), rt.kept())).collect::<HashMap<_, _>>());
            for rt in pads.values_mut() {
                rt.release_all(&mut mux);
            }
            kbm.release_all(&mut mux);
            if pname != last_profile {
                kbm = if asked { held.0 } else { Default::default() };
                for (id, rt) in pads.iter_mut() {
                    *rt = held.1.remove(id).filter(|_| asked).unwrap_or_default();
                }
                if asked {
                    crate::toast::show(&pname);
                }
            }
            asked = false;
            mux.release_all();
            last_gen = gen_now;
            last_profile = pname.clone();
            last_enabled = active;
        }

        let mut statuses = Vec::new();
        let mut first_snap = None;
        let mut first_sent = None;
        let mut first_kind = "";
        // Skip Padloom's own virtual controllers so they never feed back into the mapping.
        let connected: Vec<GamepadId> = gilrs
            .gamepads()
            .filter(|(id, gp)| !virt.is_own(*id, gp, pads.contains_key(&PadId::Lib(*id))))
            .map(|(id, _)| id)
            .collect();
        let mut inputs = Vec::new();
        for id in connected {
            let gp = gilrs.gamepad(id);
            let mut extra_pressed = Vec::new();
            let mut raw_pressed = Vec::new();
            let snap = read_pad(&gp, &config, &mut extra_pressed, &mut raw_pressed);
            inputs.push(PadInput { id: PadId::Lib(id), name: gp.name().to_string(), vendor: gp.vendor_id(), product: gp.product_id(), snap, extra_pressed, raw_pressed });
        }
        // PlayStation controllers Windows left out.
        let covered = inputs.iter().filter(|p| p.vendor == Some(SONY)).filter_map(|p| p.product).collect();
        for p in direct.pads(covered) {
            inputs.push(PadInput {
                id: PadId::Direct(p.id),
                name: p.name.to_string(),
                vendor: Some(SONY),
                product: Some(p.product),
                snap: p.input.snapshot(&config),
                extra_pressed: p.input.unnamed(),
                raw_pressed: p.input.pressed,
            });
        }
        // Motion aiming: how far each PlayStation controller has turned, while a set that aims by it is there.
        if profile.as_ref().is_some_and(|p| p.sets.iter().any(|s| s.gyro.enabled)) {
            crate::motion::want();
            for p in inputs.iter_mut().filter(|p| p.vendor == Some(SONY)) {
                p.snap.gyro = p.product.map(crate::motion::take).unwrap_or_default();
            }
        }
        // What is held goes with the clip being recorded: as it is on the real controller.
        crate::clips::inputs::feed(inputs.first().map(|p| {
            let kind = ControllerKind::detect(p.vendor, p.product, &p.name);
            (&p.snap, kind, kind == ControllerKind::PlayStation && ControllerKind::is_edge(p.vendor, p.product, &p.name))
        }));
        // The DualSense's mute button switches its orange light on and off, as it does on a PS5.
        crate::mutelight::pressed(inputs.iter().any(|p| p.vendor == Some(SONY) && p.product.is_some_and(|id| [0x0CE6, 0x0DF2].contains(&id)) && p.snap.buttons[Btn::Misc1.index()]));
        // Directly read controllers have no disconnect event, so let go of any that have gone.
        let switch_kbm = shared.switch_kbm_set.swap(u8::MAX, Ordering::AcqRel);
        if switch_kbm != u8::MAX {
            kbm.sets.apply(crate::mapping::SetEffect::Switch(switch_kbm));
        }
        let pad_paused = shared.paused[0].load(Ordering::Relaxed);
        let kbm_paused = shared.paused[1].load(Ordering::Relaxed);
        // Keys that stand in for controller inputs press them on the first controller, so they do
        // whatever those inputs are bound to. With no controller connected a stand-in takes its place.
        if let (Some(p), true) = (&profile, active && !kbm_paused) {
            if kbm.has_pad_keys(p) {
                if inputs.is_empty() {
                    inputs.push(PadInput { id: KEY_PAD, name: "Keyboard & mouse".into(), vendor: None, product: None, snap: PadSnapshot::default(), extra_pressed: Vec::new(), raw_pressed: Vec::new() });
                }
                if !fg_padloom {
                    kbm.press_pad_keys(crate::kbm::pressed, p, &mut inputs[0].snap);
                }
            }
        }
        let gone: Vec<PadId> = pads.keys().copied().filter(|id| matches!(id, PadId::Direct(_)) && !inputs.iter().any(|p| p.id == *id)).collect();
        for id in gone {
            if let Some(mut rt) = pads.remove(&id) {
                rt.release_all(&mut mux);
            }
            virt.remove(id);
        }
        let real_ids: Vec<(u16, u16)> = inputs.iter().filter_map(|p| Some((p.vendor?, p.product?))).collect();
        if shared.test_vibration.swap(false, Ordering::Relaxed) {
            test_until = Some(now_i + Duration::from_millis(500));
        }
        test_until = test_until.filter(|t| now_i < *t);
        buzzes.retain(|_, (_, until)| now_i < *until);
        let mut haptic_pads: Vec<(u16, haptics::Output)> = Vec::new();
        let mut set_light: Option<([u8; 3], crate::model::LightFx)> = None;
        crate::toast::set_enabled(config.notes);
        crate::tracker::watch(&config.tracker);
        crate::matches::sync(&config);
        let switch_to = shared.switch_set.swap(u8::MAX, Ordering::AcqRel);
        for PadInput { id, name, vendor, product, snap, extra_pressed, raw_pressed } in inputs {
            let kind = ControllerKind::detect(vendor, product, &name);
            let edge = kind == ControllerKind::PlayStation && ControllerKind::is_edge(vendor, product, &name);
            let rt = pads.entry(id).or_default();
            rt.raw_sticks = raw;
            if switch_to != u8::MAX {
                rt.sets.apply(crate::mapping::SetEffect::Switch(switch_to));
            }
            if let Some(strength) = rt.rumble.take() {
                if vendor == Some(SONY) {
                    // The controller library can't vibrate these.
                    let heavy = (strength.clamp(0.0, 1.0) * 255.0) as u8;
                    buzzes.insert(id, (Motors { heavy, light: 0 }, now_i + Duration::from_millis(70)));
                } else if let PadId::Lib(id) = id {
                    pulse_rumble(&mut gilrs, id, strength);
                }
            }
            // Rumble an emulated script asked for through HapticService.
            if vendor != Some(SONY) {
                if let (PadId::Lib(id), Some(strength)) = (id, crate::emulation::rumble_pulse()) {
                    pulse_rumble(&mut gilrs, id, strength);
                }
            }
            if first_snap.is_none() {
                first_kind = crate::scripts::kind_name(kind, edge);
            }
            first_snap.get_or_insert(snap);
            // While the on-screen keyboard is up it has the first controller, and everything else
            // sees that controller at rest.
            // Played with one hand, or with buttons that stay down by themselves, everything from
            // here on is shown the inputs that come of it.
            let mut used = snap;
            match profile.as_ref().filter(|_| active && !pad_paused) {
                Some(p) => {
                    let swapped;
                    (used, swapped) = rt.easy.apply(&p.easy, &snap, now);
                    if swapped && statuses.is_empty() {
                        crate::toast::show(crate::lang::tr(if (p.easy.hand == Some(crate::model::Side::Left)) == rt.easy.swapped { "Right side of the controller" } else { "Left side of the controller" }));
                    }
                }
                None => rt.easy = Default::default(),
            }
            let typing = config.enabled && statuses.is_empty() && crate::osk::feed(&used, kind, config.accent.rgb(false), now);
            let snap_seen = if typing { PadSnapshot::default() } else { used };
            let mut mapped = false;
            if active && !pad_paused {
                if let Some(p) = &profile {
                    rt.tick(&snap_seen, p, now, dt, &mut mux);
                    mapped = true;
                }
            }
            // The first controller speaks for the screen and the light: a set switched to is named
            // in a note, a radial menu shows what it points at, and the set's colour goes to the light bar.
            if statuses.is_empty() {
                if let Some(p) = &profile {
                    let set_now = rt.current_set().min(p.sets.len().saturating_sub(1));
                    if mapped && shown_set.is_some_and(|s| s != set_now) {
                        crate::toast::show(&crate::model::set_title(&p.sets[set_now].name, set_now));
                    }
                    shown_set = Some(set_now);
                    if vendor == Some(SONY) {
                        set_light = p.sets[set_now].light.map(|c| (c, p.sets[set_now].light_fx));
                        // For the effects that follow the buttons, triggers and stick.
                        let pressed = prev_snap.is_some_and(|was| snap.buttons.iter().zip(was.buttons).any(|(now, before)| *now && !before));
                        crate::lighting::feed(pressed, snap.triggers, snap.sticks[0]);
                    }
                    if let Some((side, slot)) = rt.radial_shown.filter(|_| mapped) {
                        let name = p.sets[set_now].sticks[side].radial_names[slot].trim();
                        let way = ["Up", "Up right", "Right", "Down right", "Down", "Down left", "Left", "Up left"][slot];
                        crate::toast::hold(if name.is_empty() { way } else { name });
                    }
                }
            }
            if config.virtual_pad {
                // With mapping off the virtual controller just mirrors the real one.
                let ps4 = config.virtual_ps4 && matches!(kind, ControllerKind::PlayStation | ControllerKind::PlayStation4);
                virt.send(id, ps4, if mapped { &rt.virt } else { &snap_seen });
            }
            if let (Some(SONY), Some(product)) = (vendor, product) {
                let game = virt.feedback.get(&id).map(|f| f.motors()).unwrap_or_default();
                let mut extra = buzzes.get(&id).map(|(m, _)| *m).unwrap_or_default();
                extra = extra.max(crate::emulation::rumble());
                if test_until.is_some() {
                    extra = extra.max(Motors { heavy: 255, light: 255 }.scaled(config.haptics.vibration.scale()));
                }
                // A set with trigger effects of its own uses those while it is the one in use.
                let mut feel = config.haptics;
                if let Some(fx) = profile.as_ref().and_then(|p| p.sets.get(rt.current_set())).and_then(|s| s.trigger_fx) {
                    feel.triggers = fx;
                }
                haptic_pads.push((product, haptics::Output::new(&feel, game, extra)));
            }
            if statuses.is_empty() {
                first_sent = config.virtual_pad.then(|| if mapped { rt.virt } else { snap_seen });
            }
            statuses.push(PadStatus { name, snap, set: rt.current_set(), kind, edge, extra_pressed, raw_pressed });
        }
        haptic_out.set(haptic_pads);
        if let Some(p) = &profile {
            mux.tick_wheel(dt, p.wheel_rate);
        }
        crate::scripts::set_pad(first_snap, first_kind);
        crate::health::feed(first_snap, first_sent, first_kind, games.first().filter(|_| fg_game).map(|g| g.1.as_str()), config.usage_stats);
        prev_snap = first_snap;
        crate::scoreboard::button(first_snap.is_some_and(|s| s.buttons[Btn::Back.index()]));
        crate::scripts::poll_hotkeys(fg_padloom);
        // Each row of sets (the controller's, the keyboard and mouse's) has its own next-set key,
        // pause key, games and tab-out rules.
        {
            let wanted = [&config.pad_row, &config.kbm_row].iter().any(|r| r.cycle.is_some() || r.pause.is_some()) || config.keyboard_key.is_some();
            if wanted {
                crate::kbm::observe();
            }
            let key = |vk: u16| crate::kbm::pressed(vk) || platform::key_is_down(vk);
            let inp = crate::scripts::Inputs { key: &key, pad: first_snap };
            // The on-screen keyboard's own button works outside games too: that is where typing is.
            match &config.keyboard_key {
                Some(hk) => {
                    if crate::scripts::just_pressed(hk, &inp, fg_padloom || !config.enabled, &mut board_was) && !crate::osk::takes(&hk.input) {
                        crate::osk::toggle();
                    }
                }
                None => board_was = None,
            }
            for (i, row) in [&config.pad_row, &config.kbm_row].into_iter().enumerate() {
                let is_kbm = i == 1;
                let st = &mut rows[i];
                let switch = if is_kbm { &shared.switch_kbm_set } else { &shared.switch_set };
                let current = if is_kbm { kbm.sets.current() } else { statuses.first().map_or(0, |s| s.set) };
                let count = profile.as_ref().map_or(1, |p| if is_kbm { p.shown_kbm_sets() } else { p.shown_sets() });
                let front_changed = st.front != front_exe;
                st.front.clone_from(&front_exe);
                let act = row.decide(&inp, fg_padloom, active, current, count, front_exe.as_deref(), front_changed, st);
                if let Some(set) = act.switch {
                    switch.store(set, Ordering::Release);
                }
                if act.toggle_pause {
                    shared.paused[i].fetch_xor(true, Ordering::AcqRel);
                }
                let paused = shared.paused[i].load(Ordering::Relaxed);
                if act.release || (paused && !st.was_paused) {
                    if is_kbm {
                        kbm.release_all(&mut mux);
                    } else {
                        for rt in pads.values_mut() {
                            rt.release_all(&mut mux);
                        }
                    }
                }
                st.was_paused = paused;
            }
        }

        // Keyboard and mouse rebinding. While Padloom is in front nothing is hidden or fired, so you
        // can still type and click in it.
        match (&profile, active && !kbm_paused) {
            (Some(p), true) => {
                crate::kbm::set_bound(kbm.bound(p).into_iter(), !fg_padloom);
                let fg = fg_padloom;
                kbm.tick(|vk| !fg && crate::kbm::pressed(vk), p, now, &mut mux);
            }
            _ => crate::kbm::set_bound(std::iter::empty(), false),
        }
        mux.tick_mouse(dt);
        if let Some(name) = mux.sink.profile.take().filter(|n| *n != pname && lock(&shared.profiles).contains_key(n)) {
            asked = true;
            if auto_matched.is_some() {
                picked = Some((name, auto_matched.clone()));
            } else {
                let mut c = shared.config();
                c.active_profile = name;
                let _ = crate::storage::save_config(&c);
                shared.set_config(c);
            }
        }

        // Hide the real controllers from games while their virtual stand-ins are running.
        // A real first-version DualShock 4 shares its ID with the virtual PS4 pad, so it's left visible.
        let hide_ids = (config.virtual_pad && !virt.failed && !virt.pads.is_empty()).then(|| {
            real_ids.into_iter().filter(|id| *id != (DS4_ID.vendor, DS4_ID.product)).collect::<Vec<_>>()
        });
        let hiding = hide_ids.as_ref().is_some_and(|v| !v.is_empty());
        hider.sync(hide_ids);
        // Hidden PlayStation controllers go dark (Steam and games can't light them), so light them
        // ourselves every few seconds; that also catches a replug.
        // A set with a colour of its own lights it too, hidden or not. And while a controller's
        // battery is low the light pulses red, if that is wanted.
        let light = set_light.or(hiding.then_some((crate::lighting::COLOUR, crate::model::LightFx::default())));
        if now_i.duration_since(low_checked) >= Duration::from_secs(2) {
            low_checked = now_i;
            low = config.haptics.low_pulse && crate::battery::snapshot().devices.iter().any(|d| d.connected && d.kind == crate::battery::Kind::Gamepad && !d.charging() && d.percent().is_some_and(|p| p <= config.battery.low_at));
        }
        let (base, fx) = light.unwrap_or_default();
        crate::lighting::show((light.is_some() || low).then_some(crate::lighting::Show { base, fx, low }));

        if now_i.duration_since(publish) >= Duration::from_millis(15) {
            publish = now_i;
            let mut st = lock(&shared.status);
            st.pads = statuses;
            st.effective_profile = pname;
            st.kbm_set = kbm.sets.current();
            st.games.clone_from(&games);
            st.auto_matched = auto_matched.clone();
            st.recent_exes = recent.iter().cloned().collect();
            st.virt = virt.state(config.virtual_pad);
            st.hide = hider.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        }

        // The controllers are read by gilrs at this pace too, and some are told to send at it.
        let hz = config.poll_hz.clamp(60, 1000);
        gilrs_core::set_update_rate(hz);
        crate::lighting::pace(hz);
        let wait;
        (due, wait) = next_turn(due, Duration::from_secs_f64(1.0 / hz as f64), Instant::now());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }

    for rt in pads.values_mut() {
        rt.release_all(&mut mux);
    }
    mux.release_all();
    virt.clear();
    haptic_out.shutdown();
    hider.shutdown();
    lock(&shared.status).running = false;
}

#[cfg(test)]
mod hardware {
    use super::*;

    /// Run by hand with one PlayStation controller plugged in: cargo test --release engine_sees_real_pad -- --ignored --nocapture
    #[test]
    #[ignore]
    fn engine_sees_real_pad() {
        // No profiles, so nothing is pressed or moved.
        let shared = Shared::new(Vec::new(), Config::default(), Vec::new());
        let engine = spawn(shared.clone());
        std::thread::sleep(Duration::from_secs(5));
        let pads = shared.status().pads;
        shared.stop.store(true, Ordering::Relaxed);
        engine.join().unwrap();
        println!("{pads:?}");
        assert_eq!(pads.len(), 1, "seen once, however it's read");
    }

    /// Run by hand: vibration sent to temporary virtual controllers, as a game would, comes back.
    #[test]
    #[ignore]
    fn game_vibration_comes_back() {
        #[repr(C)]
        struct Vibration(u16, u16);
        #[link(name = "xinput")]
        unsafe extern "system" {
            fn XInputSetState(user: u32, v: *const Vibration) -> u32;
        }
        let mut v = Virtual::default();
        let s = PadSnapshot::default();
        for ps4 in [true, false] {
            let id = PadId::Direct(0);
            v.send(id, ps4, &s);
            assert!(!v.failed && v.pads[&id].serial().is_some());
            // Other programs reset a new controller's vibration in its first few seconds.
            std::thread::sleep(Duration::from_secs(6));
            if ps4 {
                let path = crate::lighting::hid_paths().into_iter().find(|p| p.to_ascii_lowercase().contains("vid_054c&pid_05c4")).expect("virtual PS4 pad");
                let (h, len) = crate::lighting::open_output(&path).unwrap();
                let mut r = vec![0u8; len];
                (r[0], r[1], r[4], r[5]) = (0x05, 0x01, 100, 200);
                assert!(h.write(&r));
                std::thread::sleep(Duration::from_millis(300));
                assert_eq!(v.feedback[&id].motors(), Motors { heavy: 200, light: 100 });
                // A burst ending in a stop, then the same again.
                for strength in [50, 0, 90, 0] {
                    r[5] = strength;
                    r[4] = strength;
                    assert!(h.write(&r));
                }
                std::thread::sleep(Duration::from_millis(300));
                assert_eq!(v.feedback[&id].motors(), Motors::default());
                (r[4], r[5]) = (100, 200);
                assert!(h.write(&r));
            } else {
                println!("XInput: {:?}", (0..4).map(|i| unsafe { XInputSetState(i, &Vibration(200 * 257, 100 * 257)) }).collect::<Vec<_>>());
            }
            std::thread::sleep(Duration::from_millis(500));
            println!("ps4 {ps4}: {:?}", v.feedback[&id].motors());
            assert_eq!(v.feedback[&id].motors(), Motors { heavy: 200, light: 100 });
        }
        v.clear();
    }

    /// Run by hand with a DualSense on USB: it vibrates for half a second and its triggers stiffen.
    #[test]
    #[ignore]
    fn vibrates_real_pad() {
        let mut config = Config::default();
        config.haptics.triggers = [crate::model::TriggerFx::Resistance; 2];
        let out = haptics::Output::new(&config.haptics, Motors::default(), Motors { heavy: 120, light: 120 });
        let mut w = haptics::Writer::start();
        w.set(vec![(0x0CE6, out)]);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(w.connected(), 1, "the controller took the report");
        w.shutdown();
        assert_eq!(w.connected(), 0, "and was let go");
    }
}

#[cfg(test)]
mod row_tests {
    use super::*;

    #[test]
    fn turns_keep_to_their_schedule() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        // Work that takes 3 of the 4 ms leaves one to wait, and so does having slept too long before.
        assert_eq!(next_turn(start, ms(4), start + ms(3)), (start + ms(4), ms(1)));
        // A late turn is followed at once, and the ones after it are a whole period apart again.
        let (due, wait) = next_turn(start, ms(4), start + ms(30));
        assert_eq!((due, wait), (start + ms(30), Duration::ZERO));
        assert_eq!(next_turn(due, ms(4), due), (due + ms(4), ms(4)));
    }

    #[test]
    fn a_virtual_ps4_pad_shows_the_real_touchpad_and_ps_button() {
        let with = |held: &[Btn]| {
            let mut s = PadSnapshot::default();
            held.iter().for_each(|b| s.buttons[b.index()] = true);
            s
        };
        // Only those two are borrowed: the rest is what the virtual controller itself says.
        let mut shown = with(&[Btn::A]);
        merge_specials(&mut shown, &[with(&[Btn::B]), with(&[Btn::Touchpad, Btn::X])]);
        assert_eq!(shown, with(&[Btn::A, Btn::Touchpad]));
        merge_specials(&mut shown, &[with(&[Btn::Guide])]);
        assert_eq!(shown, with(&[Btn::A, Btn::Touchpad, Btn::Guide]));
        // Nothing real, nothing added.
        let mut shown = with(&[Btn::A]);
        merge_specials(&mut shown, &[]);
        assert_eq!(shown, with(&[Btn::A]));
    }
    use crate::model::{GameSet, RowCfg};
    use crate::scripts::{HotInput, Hotkey, Inputs};

    fn key(vk: u16) -> Option<Hotkey> {
        Some(Hotkey { mods: Vec::new(), input: HotInput::Key(vk) })
    }
    /// One look at the row with these keys held and this app in front.
    fn look(row: &RowCfg, st: &mut RowState, keys: &[u16], front: &str, current: usize, quiet: bool, active: bool) -> RowAct {
        let down = |vk: u16| keys.contains(&vk);
        let changed = st.front.as_deref() != Some(front);
        st.front = Some(front.to_string());
        row.decide(&Inputs { key: &down, pad: None }, quiet, active, current, 3, Some(front), changed, st)
    }

    #[test]
    fn next_set_key_cycles_and_wraps_once_per_press() {
        let row = RowCfg { cycle: key(0x78), ..Default::default() };
        let mut st = RowState::default();
        assert_eq!(look(&row, &mut st, &[], "game.exe", 0, false, true), RowAct::default());
        assert_eq!(look(&row, &mut st, &[0x78], "game.exe", 0, false, true).switch, Some(1));
        assert_eq!(look(&row, &mut st, &[0x78], "game.exe", 1, false, true).switch, None);
        look(&row, &mut st, &[], "game.exe", 1, false, true);
        assert_eq!(look(&row, &mut st, &[0x78], "game.exe", 2, false, true).switch, Some(0));
        // Not with mapping off, and not while Padloom is in front.
        look(&row, &mut st, &[], "game.exe", 0, false, true);
        assert_eq!(look(&row, &mut st, &[0x78], "game.exe", 0, false, false).switch, None);
        look(&row, &mut st, &[], "game.exe", 0, false, true);
        assert_eq!(look(&row, &mut st, &[0x78], "padloom.exe", 0, true, true).switch, None);
    }

    #[test]
    fn each_row_answers_only_to_its_own_keys() {
        let (pad, kbm) = (RowCfg { cycle: key(0x78), pause: key(0x79), ..Default::default() }, RowCfg { cycle: key(0x7A), ..Default::default() });
        let (mut a, mut b) = (RowState::default(), RowState::default());
        look(&pad, &mut a, &[], "game.exe", 0, false, true);
        look(&kbm, &mut b, &[], "game.exe", 0, false, true);
        // The keyboard row's key moves only the keyboard row on.
        assert_eq!(look(&pad, &mut a, &[0x7A], "game.exe", 0, false, true), RowAct::default());
        assert_eq!(look(&kbm, &mut b, &[0x7A], "game.exe", 0, false, true).switch, Some(1));
        // The pause key flips once per press, and works with mapping off too.
        look(&pad, &mut a, &[], "game.exe", 0, false, true);
        assert!(look(&pad, &mut a, &[0x79], "game.exe", 0, false, false).toggle_pause);
        assert!(!look(&pad, &mut a, &[0x79], "game.exe", 0, false, false).toggle_pause);
    }

    #[test]
    fn tabbing_out_lets_go_and_games_bring_their_set() {
        let row = RowCfg { release_on_tab_out: true, first_on_tab_out: true, games: vec![GameSet { exe: "game.exe".into(), set: 2 }], ..Default::default() };
        let mut st = RowState::default();
        // Into the game: everything is let go, and its set comes on rather than the first.
        assert_eq!(look(&row, &mut st, &[], "game.exe", 1, false, true), RowAct { switch: Some(2), toggle_pause: false, release: true });
        // Staying there does nothing.
        assert_eq!(look(&row, &mut st, &[], "game.exe", 2, false, true), RowAct::default());
        // Over to Padloom: nothing is let go or switched, so you can look at what you were on.
        assert_eq!(look(&row, &mut st, &[], "padloom.exe", 2, true, true), RowAct::default());
        // Out to the desktop: let go, back to the first set.
        assert_eq!(look(&row, &mut st, &[], "explorer.exe", 2, false, true), RowAct { switch: Some(0), toggle_pause: false, release: true });
        // Without the options, tabbing out changes nothing.
        let plain = RowCfg::default();
        let mut st = RowState::default();
        look(&plain, &mut st, &[], "game.exe", 1, false, true);
        assert_eq!(look(&plain, &mut st, &[], "explorer.exe", 1, false, true), RowAct::default());
    }
}
