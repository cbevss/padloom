//! Vibration and adaptive triggers on PlayStation controllers.
//!
//! Games that use Padloom's virtual controller send their vibration to it, so `listen` picks that up
//! and the engine passes it to the real controller. The virtual controllers can't receive PS5 trigger
//! effects, so Padloom makes its own. Over a cable or Bluetooth, like `lighting`. Nothing is written until a setting or
//! game asks for something, so controllers are otherwise left to Steam and games.

use crate::lighting::{Handle, Pad, interface_paths, open_output, pad_kind};
use crate::model::{PadHaptics, Level, TriggerFx};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use windows_sys::core::GUID;

/// Motor strengths, 0 to 255: the heavy (left) and light (right) motor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motors {
    pub heavy: u8,
    pub light: u8,
}

impl Motors {
    pub fn max(self, o: Motors) -> Motors {
        Motors { heavy: self.heavy.max(o.heavy), light: self.light.max(o.light) }
    }
    pub fn scaled(self, by: f32) -> Motors {
        let f = |v: u8| (v as f32 * by).round().clamp(0.0, 255.0) as u8;
        Motors { heavy: f(self.heavy), light: f(self.light) }
    }
}

/// A DualSense trigger effect: its mode byte and ten parameters.
type Effect = [u8; 11];
const NO_EFFECT: Effect = [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Everything one controller should be doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    pub motors: Motors,
    /// [L2, R2]
    triggers: [Effect; 2],
}

impl Default for Output {
    fn default() -> Self {
        Self { motors: Motors::default(), triggers: [NO_EFFECT; 2] }
    }
}

impl Output {
    /// `game` is the vibration the game asked for; `extra` is Padloom's own (stick buzz, test).
    pub fn new(cfg: &PadHaptics, game: Motors, extra: Motors) -> Self {
        Self {
            motors: game.scaled(cfg.vibration.scale()).max(extra),
            triggers: cfg.triggers.map(|fx| effect(fx, cfg.trigger_level, game)),
        }
    }
}

/// Packs a strength (1 to 8) for trigger zones `from..10`, as the controller expects it.
fn zones(from: usize, strength: u8) -> [u8; 6] {
    let (mut on, mut force) = (0u16, 0u32);
    for z in from..10 {
        on |= 1 << z;
        force |= ((strength - 1) as u32) << (3 * z);
    }
    let (o, f) = (on.to_le_bytes(), force.to_le_bytes());
    [o[0], o[1], f[0], f[1], f[2], f[3]]
}

fn effect(fx: TriggerFx, level: Level, game: Motors) -> Effect {
    let strength = match level {
        Level::Off => return NO_EFFECT,
        Level::Weak => 3,
        Level::Medium => 5,
        Level::Strong => 8,
    };
    let vibrate = |from: usize, amplitude: u8, hz: u8| {
        let mut e = [0u8; 11];
        e[0] = 0x26;
        e[1..7].copy_from_slice(&zones(from, amplitude));
        e[9] = hz;
        e
    };
    match fx {
        TriggerFx::Off => NO_EFFECT,
        TriggerFx::Resistance => {
            let mut e = [0u8; 11];
            e[0] = 0x21;
            e[1..7].copy_from_slice(&zones(1, strength));
            e
        }
        TriggerFx::Click => {
            // Firm between zones 2 and 5, then gives way.
            let mut e = [0u8; 11];
            e[0] = 0x25;
            e[1] = 1 << 2 | 1 << 5;
            e[3] = strength - 1;
            e
        }
        TriggerFx::Buzz => vibrate(2, strength, 25),
        TriggerFx::Game => match game.heavy.max(game.light) {
            0 => NO_EFFECT,
            m => vibrate(0, (m as f32 / 255.0 * strength as f32).ceil().clamp(1.0, 8.0) as u8, 40),
        },
    }
}

/// The report that takes a controller from `was` to `now`, or None if there's nothing to say.
/// Only the parts in use are marked valid, so the rest stays with Steam or the game.
fn report(pad: &Pad, len: usize, was: &Output, now: &Output) -> Option<Vec<u8>> {
    let motors = now.motors != Motors::default() || was.motors != now.motors;
    let trigger = |i: usize| now.triggers[i] != NO_EFFECT || was.triggers[i] != now.triggers[i];
    let mut v = vec![0u8; len];
    match pad {
        Pad::DualSense if len == 48 || len == 64 => {
            v[0] = 0x02;
            if motors {
                v[1] |= 0x01 | 0x02;
                v[3] = now.motors.light;
                v[4] = now.motors.heavy;
            }
            if trigger(1) {
                v[1] |= 0x04;
                v[11..22].copy_from_slice(&now.triggers[1]);
            }
            if trigger(0) {
                v[1] |= 0x08;
                v[22..33].copy_from_slice(&now.triggers[0]);
            }
            (v[1] != 0).then_some(v)
        }
        Pad::Ds4 if motors && (len == 32 || len == 64) => {
            v[0] = 0x05;
            v[1] = 0x01;
            v[4] = now.motors.light;
            v[5] = now.motors.heavy;
            Some(v)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Wanted {
    /// By USB product ID: two controllers of the same model act together.
    pads: Vec<(u16, Output)>,
    changed: bool,
    stop: bool,
    /// Controllers currently being written to (checked by the hardware test).
    active: usize,
}

/// Writes outputs from its own thread so polling never waits on a controller.
pub struct Writer {
    shared: Arc<(Mutex<Wanted>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Writer {
    pub fn start() -> Self {
        let shared = Arc::new((Mutex::new(Wanted::default()), Condvar::new()));
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("padloom-PadHaptics".into()).spawn(move || write_loop(&s)).ok();
        Self { shared, thread }
    }

    pub fn set(&self, mut pads: Vec<(u16, Output)>) {
        pads.retain(|(_, o)| *o != Output::default());
        let mut w = lock(&self.shared.0);
        if w.pads != pads {
            w.pads = pads;
            w.changed = true;
            self.shared.1.notify_one();
        }
    }

    #[cfg(test)]
    pub fn connected(&self) -> usize {
        lock(&self.shared.0).active
    }

    /// Stops all vibration and trigger effects, and waits for it.
    pub fn shutdown(&mut self) {
        {
            let mut w = lock(&self.shared.0);
            w.pads.clear();
            w.stop = true;
            self.shared.1.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Device {
    handle: Handle,
    pad: Pad,
    product: u16,
    len: usize,
    last: Output,
}

fn write_loop(shared: &(Mutex<Wanted>, Condvar)) {
    /// Effects are sent again this often, which covers a replug or Steam resetting them.
    const REFRESH: Duration = Duration::from_secs(2);
    let mut devices: HashMap<String, Device> = HashMap::new();
    let mut scanned: Option<Instant> = None;
    let missing = |devices: &HashMap<String, Device>, pads: &[(u16, Output)]| pads.iter().any(|(id, _)| !devices.values().any(|d| d.product == *id));
    loop {
        let (pads, stop) = {
            let mut w = lock(&shared.0);
            if !w.changed && !w.stop {
                w = if w.pads.is_empty() {
                    shared.1.wait(w).unwrap_or_else(|e| e.into_inner())
                } else {
                    let wait = if missing(&devices, &w.pads) { REFRESH / 4 } else { REFRESH };
                    shared.1.wait_timeout(w, wait).unwrap_or_else(|e| e.into_inner()).0
                };
            }
            w.changed = false;
            (w.pads.clone(), w.stop)
        };
        let every = if missing(&devices, &pads) { REFRESH / 4 } else { REFRESH };
        if !pads.is_empty() && scanned.is_none_or(|t| t.elapsed() >= every) {
            scanned = Some(Instant::now());
            for path in crate::lighting::hid_paths() {
                if devices.contains_key(&path) {
                    continue;
                }
                if let Some((pad, product)) = pad_kind(&path) {
                    if let Some((handle, len)) = open_output(&path) {
                        devices.insert(path, Device { handle, pad, product, len, last: Output::default() });
                    }
                }
            }
        }
        devices.retain(|_, d| {
            let now = pads.iter().find(|(id, _)| *id == d.product).map(|(_, o)| *o).unwrap_or_default();
            let ok = crate::lighting::framed(&d.pad, d.len, |n| report(&d.pad, n, &d.last, &now)).is_none_or(|r| crate::lighting::send(&d.handle, &r, d.len));
            d.last = now;
            // Idle controllers stay open so the next pulse is instant. Unplugged ones fail and go.
            ok
        });
        lock(&shared.0).active = devices.values().filter(|d| d.last != Output::default()).count();
        if stop {
            return;
        }
    }
}

/// Vibration a game sent to one virtual controller. Dropping it ends its listener.
pub struct Feedback(Arc<AtomicU32>);

impl Feedback {
    pub fn motors(&self) -> Motors {
        let [heavy, light, ..] = self.0.load(Ordering::Relaxed).to_le_bytes();
        Motors { heavy, light }
    }
}

/// ViGEmBus's device interface.
const VIGEM: GUID = GUID::from_u128(0x96E42B22_F5E9_42F8_B043_ED0F932F014F);
const XUSB_REQUEST_NOTIFICATION: u32 = 0x2AE804;
const DS4_AWAIT_OUTPUT: u32 = 0x2AE820;

/// Starts collecting the vibration games send to virtual controller `serial`.
pub fn listen(serial: u32, ps4: bool) -> Feedback {
    let state = Arc::new(AtomicU32::new(0));
    let weak = Arc::downgrade(&state);
    let _ = std::thread::Builder::new().name("padloom-feedback".into()).spawn(move || listen_loop(serial, ps4, weak));
    Feedback(state)
}

fn listen_loop(serial: u32, ps4: bool, state: Weak<AtomicU32>) {
    let Some(bus) = interface_paths(&VIGEM).iter().find_map(|p| Handle::open_overlapped(p)) else { return };
    let (code, size) = if ps4 { (DS4_AWAIT_OUTPUT, 72) } else { (XUSB_REQUEST_NOTIFICATION, 12) };
    let mut errors = 0;
    while errors < 100 {
        // The size and serial, then what the game sent.
        let mut buf = [0u8; 72];
        buf[..4].copy_from_slice(&(size as u32).to_le_bytes());
        buf[4..8].copy_from_slice(&serial.to_le_bytes());
        // Answered when the game sends something. The driver leaves PS4 requests waiting even after
        // the virtual controller is unplugged, so check now and then whether anyone still listens.
        let Ok(ok) = bus.control(code, &mut buf[..size], || state.strong_count() > 0) else { return };
        if !ok {
            errors += 1;
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        errors = 0;
        let Some(state) = state.upgrade() else { return };
        if let Some(m) = parse(&buf[..size], serial, ps4) {
            state.store(u32::from_le_bytes([m.heavy, m.light, 0, 0]), Ordering::Relaxed);
        }
    }
    if let Some(s) = state.upgrade() {
        s.store(0, Ordering::Relaxed);
    }
}

/// The motor strengths in a driver reply, if it's about this controller's vibration.
fn parse(buf: &[u8], serial: u32, ps4: bool) -> Option<Motors> {
    if !ps4 {
        return Some(Motors { heavy: buf[8], light: buf[9] });
    }
    // Every listener gets every PS4 pad's reports, and some only change the light.
    let mine = buf[4..8] == serial.to_le_bytes();
    let r = &buf[8..];
    (mine && r[0] == 0x05 && r[1] & 0x01 != 0).then(|| Motors { heavy: r[5], light: r[4] })
}
#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Motors = Motors { heavy: 255, light: 100 };

    #[test]
    fn settings_shape_the_output() {
        let mut c = PadHaptics::default();
        let o = Output::new(&c, FULL, Motors::default());
        assert_eq!((o.motors, o.triggers), (FULL, [NO_EFFECT; 2]), "vibration passes through, triggers are off");
        c.vibration = Level::Off;
        c.triggers = [TriggerFx::Resistance, TriggerFx::Game];
        let o = Output::new(&c, FULL, Motors { heavy: 0, light: 9 });
        assert_eq!(o.motors, Motors { heavy: 0, light: 9 }, "only Padloom's own");
        assert_eq!((o.triggers[0][0], o.triggers[1][0]), (0x21, 0x26));
        assert_eq!(Output::new(&c, Motors::default(), Motors::default()).triggers[1], NO_EFFECT);
    }

    #[test]
    fn driver_replies() {
        let mut b = [0u8; 72];
        (b[4], b[8], b[9], b[12], b[13]) = (3, 0x05, 0x01, 100, 200);
        assert_eq!(parse(&b, 3, true), Some(Motors { heavy: 200, light: 100 }));
        assert_eq!(parse(&b, 4, true), None, "another virtual controller");
        b[9] = 0x02;
        assert_eq!(parse(&b, 3, true), None, "light only");
        assert_eq!(parse(&[12, 0, 0, 0, 1, 0, 0, 0, 200, 100, 0, 0], 1, false), Some(Motors { heavy: 200, light: 100 }));
    }

    #[test]
    fn trigger_effects() {
        let e = |fx, l| effect(fx, l, FULL);
        // Zones 1 to 9 at full strength (7 in each 3-bit slot).
        assert_eq!(e(TriggerFx::Resistance, Level::Strong)[..7], [0x21, 0xFE, 0x03, 0xF8, 0xFF, 0xFF, 0x3F]);
        assert_eq!(e(TriggerFx::Click, Level::Weak)[..4], [0x25, 0x24, 0, 2]);
        assert_eq!(e(TriggerFx::Buzz, Level::Medium)[9], 25);
        assert_eq!(e(TriggerFx::Click, Level::Off), NO_EFFECT);
    }

    #[test]
    fn reports_touch_only_what_changes() {
        let off = Output::default();
        assert!(report(&Pad::DualSense, 48, &off, &off).is_none(), "left alone when unused");
        let on = Output { motors: FULL, ..off };
        let r = report(&Pad::DualSense, 48, &off, &on).unwrap();
        assert_eq!((r[0], r[1], r[2], r[3], r[4]), (0x02, 0x03, 0, 100, 255));
        let r = report(&Pad::DualSense, 48, &on, &off).unwrap();
        assert_eq!((r[1], r[3], r[4]), (0x03, 0, 0), "stops");
        let mut t = off;
        t.triggers[1][0] = 0x21;
        let r = report(&Pad::DualSense, 48, &off, &t).unwrap();
        assert_eq!((r[1], r[11], r[22]), (0x04, 0x21, 0), "R2 only");
        assert_eq!(report(&Pad::DualSense, 48, &t, &off).unwrap()[11], 0x05, "effect ends");
        let r = report(&Pad::Ds4, 32, &off, &on).unwrap();
        assert_eq!((r[0], r[1], r[4], r[5]), (0x05, 0x01, 100, 255));
        assert!(report(&Pad::Ds4, 32, &off, &t).is_none(), "no adaptive triggers");
        assert!(report(&Pad::DualSense, 547, &off, &on).is_none(), "Bluetooth is left alone");
    }
}
