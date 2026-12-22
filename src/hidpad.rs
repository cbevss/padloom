//! Reads PlayStation controllers straight from their HID reports. Padloom normally gets controllers
//! from Windows (through gilrs), but that list is sometimes empty even though the controller works,
//! so any PlayStation controller Windows leaves out is read here instead.

use crate::engine::code_key;
use crate::lighting::hid_paths;
use crate::mapping::PadSnapshot;
use crate::model::{Btn, Config};
use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

pub const SONY: u16 = 0x054C;
const DUALSENSE: u16 = 0x0CE6;
const EDGE: u16 = 0x0DF2;
const DS4_V2: u16 = 0x09CC;

/// How long Windows gets to list a controller before it's read directly.
const GRACE: Duration = Duration::from_secs(2);
const SCAN_EVERY: Duration = Duration::from_millis(500);

/// Raw codes match the ones gilrs gives these controllers, so Button setup and Learn carry over.
const CODES: [(Btn, u32); 17] = [
    (Btn::X, 0), (Btn::A, 1), (Btn::B, 2), (Btn::Y, 3), (Btn::LB, 4), (Btn::RB, 5),
    (Btn::Back, 8), (Btn::Start, 9), (Btn::LStick, 10), (Btn::RStick, 11), (Btn::Guide, 12),
    (Btn::Touchpad, 13), (Btn::Misc1, 14),
    (Btn::DUp, u32::MAX - 3), (Btn::DRight, u32::MAX - 2), (Btn::DDown, u32::MAX - 1), (Btn::DLeft, u32::MAX),
];

/// The raw code a PlayStation controller gives a button, read directly or through Windows. These
/// are the codes Button setup learns from one, built in so it works without being set up.
pub fn default_code(b: Btn) -> Option<u32> {
    CODES.iter().find(|(x, _)| *x == b).map(|(_, c)| *c)
}

/// Whether a controller is one of the PlayStation ones those codes are for.
pub fn has_default_codes(vendor: Option<u16>, product: Option<u16>) -> bool {
    vendor == Some(SONY) && product.is_some_and(|p| [DUALSENSE, EDGE, DS4_V2, 0x05C4].contains(&p))
}

/// One decoded input report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    /// Raw codes of every pressed button.
    pub pressed: Vec<u32>,
    sticks: [[f32; 2]; 2],
    triggers: [f32; 2],
}

impl Input {
    pub fn snapshot(&self, config: &Config) -> PadSnapshot {
        let mut s = PadSnapshot { triggers: self.triggers, sticks: self.sticks, ..Default::default() };
        for (i, b) in Btn::ALL.into_iter().enumerate() {
            // A code recorded by Button setup wins, as it does for controllers read through Windows.
            let code = config.extra_codes.get(&code_key(b)).copied().or_else(|| CODES.iter().find(|(x, _)| *x == b).map(|(_, c)| *c));
            s.buttons[i] = code.is_some_and(|c| self.pressed.contains(&c));
        }
        s
    }

    /// Pressed buttons Windows has no name for (touchpad click and mute), offered by "Learn".
    pub fn unnamed(&self) -> Vec<u32> {
        self.pressed.iter().copied().filter(|c| (13..=14).contains(c)).collect()
    }
}

/// Product ID of a controller this module can read. The first-version DualShock 4 (05C4) is left out:
/// Padloom's own virtual PS4 controller has the same ID.
pub(crate) fn product(path: &str) -> Option<u16> {
    let p = path.to_ascii_lowercase();
    // USB paths say vid_054c&pid_0ce6; Bluetooth ones say vid&0002054c_pid&0ce6.
    if !p.contains("vid_054c") && !p.contains("vid&0002054c") {
        return None;
    }
    [DUALSENSE, EDGE, DS4_V2].into_iter().find(|id| p.contains(&format!("pid_{id:04x}")) || p.contains(&format!("pid&{id:04x}")))
}

/// Decodes a report, or None if it isn't an input report this understands.
fn parse(pid: u16, bluetooth: bool, r: &[u8]) -> Option<Input> {
    let dualsense = pid != DS4_V2;
    // Where the sticks start, and whether the triggers come before the buttons (full DualSense report).
    let (at, full) = match (*r.first()?, dualsense, bluetooth) {
        (0x01, true, false) => (1, true),
        (0x31, true, true) => (2, true),
        (0x11, false, true) => (3, false),
        // DualShock 4 over USB, and the basic Bluetooth report of both controllers.
        (0x01, _, _) => (1, false),
        _ => return None,
    };
    let d = r.get(at..at + if full { 10 } else { 9 })?;
    let (lt, rt, b) = if full { (d[4], d[5], [d[7], d[8], d[9]]) } else { (d[7], d[8], [d[4], d[5], d[6]]) };

    let mut pressed = Vec::new();
    for i in 0..4 {
        if b[0] & (0x10 << i) != 0 {
            pressed.push(i);
        }
    }
    for i in 0..8 {
        if b[1] & (1 << i) != 0 {
            pressed.push(4 + i);
        }
    }
    // The DualShock 4 has no mute button: its upper bits there are a report counter.
    for i in 0..if full { 3 } else { 2 } {
        if b[2] & (1 << i) != 0 {
            pressed.push(12 + i);
        }
    }
    let hat = b[0] & 0x0F;
    // Clockwise from up; 8 is centred.
    for (code, on) in [(u32::MAX - 3, [7, 0, 1]), (u32::MAX - 2, [1, 2, 3]), (u32::MAX - 1, [3, 4, 5]), (u32::MAX, [5, 6, 7])] {
        if on.contains(&hat) {
            pressed.push(code);
        }
    }
    let axis = |v: u8| (v as f32 / 127.5 - 1.0).clamp(-1.0, 1.0);
    Some(Input {
        pressed,
        sticks: [[axis(d[0]), -axis(d[1])], [axis(d[2]), -axis(d[3])]],
        triggers: [lt as f32 / 255.0, rt as f32 / 255.0],
    })
}

/// How fast the controller is turning, read from the same reports: degrees a second aiming up,
/// turning right, and rolling to the right. None for a report that carries no motion.
pub(crate) fn gyro(pid: u16, bluetooth: bool, r: &[u8]) -> Option<[f32; 3]> {
    let dualsense = pid != DS4_V2;
    // Where the three speeds start: after the sticks, buttons and counters.
    let at = match (*r.first()?, dualsense, bluetooth) {
        (0x01, true, false) => 16,
        (0x31, true, true) => 17,
        (0x01, false, false) => 13,
        (0x11, false, true) => 15,
        _ => return None,
    };
    let d = r.get(at..at + 6)?;
    let v = |i: usize| i16::from_le_bytes([d[i], d[i + 1]]) as f32;
    // The sensor counts about 16.4 to a degree a second. It reads turning about the axis to the
    // right (which aims up), the axis out of the top (which turns left) and the axis towards you.
    const PER_DEGREE: f32 = 16.4;
    Some([v(0) / PER_DEGREE, -v(2) / PER_DEGREE, -v(4) / PER_DEGREE])
}

/// A controller being read directly.
#[derive(Clone, Debug)]
pub struct Pad {
    pub id: usize,
    pub product: u16,
    pub name: &'static str,
    pub input: Input,
}

struct Entry {
    pad: Pad,
    /// Cleared when Windows lists the controller after all; its reader then stops.
    wanted: bool,
}

#[derive(Default)]
struct State {
    open: HashMap<String, Entry>,
    /// Product IDs Windows already lists.
    covered: Vec<u16>,
    next_id: usize,
}

/// Finds and reads controllers on background threads. Dropping it stops them.
pub struct DirectPads(Arc<Mutex<State>>);

fn lock(s: &Mutex<State>) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl DirectPads {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let weak = Arc::downgrade(&state);
        let _ = std::thread::Builder::new().name("padloom-hid-scan".into()).spawn(move || scan(weak));
        Self(state)
    }

    /// Controllers Windows doesn't list. `covered` is the Sony product IDs it does.
    pub fn pads(&self, covered: Vec<u16>) -> Vec<Pad> {
        let mut s = lock(&self.0);
        let mut v: Vec<Pad> = s.open.values().filter(|e| !covered.contains(&e.pad.product)).map(|e| e.pad.clone()).collect();
        s.covered = covered;
        v.sort_by_key(|p| p.id);
        v
    }
}

fn scan(weak: Weak<Mutex<State>>) {
    // When each controller was first seen without Windows listing it.
    let mut missing: HashMap<String, Instant> = HashMap::new();
    loop {
        // Listing devices is the slow part, so it happens outside the lock.
        let found: Vec<(String, u16)> = hid_paths().into_iter().filter_map(|p| product(&p).map(|id| (p, id))).collect();
        let Some(state) = weak.upgrade() else { return };
        {
            let mut s = lock(&state);
            let covered = s.covered.clone();
            for e in s.open.values_mut() {
                e.wanted = !covered.contains(&e.pad.product);
            }
            missing.retain(|p, _| found.iter().any(|(f, id)| f == p && !covered.contains(id)));
            for (path, product) in found {
                if covered.contains(&product) || s.open.contains_key(&path) {
                    continue;
                }
                if missing.entry(path.clone()).or_insert_with(Instant::now).elapsed() < GRACE {
                    continue;
                }
                let Some(h) = open(&path) else { continue };
                let name = match product {
                    EDGE => "DualSense Edge Wireless Controller",
                    DS4_V2 => "DualShock 4 Wireless Controller",
                    _ => "DualSense Wireless Controller",
                };
                let id = s.next_id;
                s.next_id += 1;
                s.open.insert(path.clone(), Entry { pad: Pad { id, product, name, input: Input::default() }, wanted: true });
                let w = weak.clone();
                let spawned = std::thread::Builder::new().name("padloom-hid-read".into()).spawn({
                    let path = path.clone();
                    move || read(h, path, product, w)
                });
                if spawned.is_err() {
                    s.open.remove(&path);
                } else {
                    crate::pictures::log(&format!("Windows didn't list the {name}; reading it directly"));
                }
            }
        }
        drop(state);
        std::thread::sleep(SCAN_EVERY);
    }
}

pub(crate) struct Handle(HANDLE);
// A device handle can be used from any thread.
unsafe impl Send for Handle {}
impl Handle {
    /// Waits for the next report. None once the controller has gone.
    pub(crate) fn read(&self, buf: &mut [u8]) -> Option<usize> {
        let mut n = 0u32;
        (unsafe { ReadFile(self.0, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) } != 0).then_some(n as usize)
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn open(path: &str) -> Option<Handle> {
    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let h = unsafe { CreateFileW(wide.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

/// Reads reports until the controller is unplugged or no longer wanted.
fn read(h: Handle, path: String, product: u16, weak: Weak<Mutex<State>>) {
    let bluetooth = !path.to_ascii_lowercase().contains("vid_054c");
    // Big enough for the longest report of any of these controllers (547 bytes).
    let mut buf = [0u8; 1024];
    loop {
        let mut n = 0u32;
        let ok = unsafe { ReadFile(h.0, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) } != 0;
        let Some(state) = weak.upgrade() else { return };
        let mut s = lock(&state);
        let Some(e) = s.open.get_mut(&path) else { return };
        if !ok || !e.wanted {
            s.open.remove(&path);
            return;
        }
        if let Some(input) = parse(product, bluetooth, &buf[..n as usize]) {
            e.pad.input = input;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(s: &PadSnapshot) -> Vec<Btn> {
        Btn::ALL.into_iter().enumerate().filter(|(i, _)| s.buttons[*i]).map(|(_, b)| b).collect()
    }

    /// A DualSense USB report at rest.
    fn idle() -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[0] = 1;
        r[1..5].fill(128);
        r[8] = 8;
        r
    }

    #[test]
    fn playstation_buttons_work_without_button_setup() {
        // What Button setup learned from a DualSense, button by button: the same as what is built in.
        let learned = [("X", 0u32), ("A", 1), ("B", 2), ("Y", 3), ("LB", 4), ("RB", 5), ("Back", 8), ("Start", 9), ("LStick", 10), ("RStick", 11), ("Guide", 12), ("Touchpad", 13), ("Misc1", 14), ("DUp", 4294967292), ("DRight", 4294967293), ("DDown", 4294967294), ("DLeft", 4294967295)];
        for b in Btn::ALL {
            let want = learned.iter().find(|(k, _)| *k == code_key(b)).map(|(_, c)| *c);
            assert_eq!(default_code(b), want, "{b:?}");
        }
        // Only for the PlayStation controllers they were learned from.
        assert!(has_default_codes(Some(SONY), Some(DUALSENSE)) && has_default_codes(Some(SONY), Some(0x05C4)));
        assert!(!has_default_codes(Some(0x045E), Some(DUALSENSE)) && !has_default_codes(Some(SONY), Some(0x0268)) && !has_default_codes(None, None));
    }

    #[test]
    fn finds_usb_and_bluetooth_but_not_the_virtual_pad() {
        assert_eq!(product(r"\\?\hid#vid_054c&pid_0ce6&mi_03#8&e7e10de&0&0000#{4d1e55b2}"), Some(DUALSENSE));
        assert_eq!(product(r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0df2#9&1#{4d1e55b2}"), Some(EDGE));
        assert_eq!(product(r"\\?\hid#vid_054c&pid_05c4#2&18dd2c13#{4d1e55b2}"), None);
        assert_eq!(product(r"\\?\hid#vid_045e&pid_0ce6#x"), None);
    }

    #[test]
    fn dualsense_usb_report() {
        let c = Config::default();
        let rest = parse(DUALSENSE, false, &idle()).unwrap().snapshot(&c);
        assert!(on(&rest).is_empty());
        assert!(rest.sticks.iter().flatten().all(|v| v.abs() < 0.01));

        let mut r = idle();
        (r[1], r[2], r[5], r[6]) = (255, 0, 255, 51); // left stick right and up, L2 full, R2 a fifth
        (r[8], r[9], r[10]) = (0x21, 0x21, 0x07); // Cross + up-right, L1 + Options, PS + touchpad + mute
        let s = parse(DUALSENSE, false, &r).unwrap().snapshot(&c);
        assert_eq!(s.sticks[0], [1.0, 1.0]);
        assert_eq!(s.triggers, [1.0, 0.2]);
        let want = [Btn::A, Btn::LB, Btn::Start, Btn::Guide, Btn::DUp, Btn::DRight, Btn::Touchpad, Btn::Misc1];
        assert_eq!(on(&s), Btn::ALL.into_iter().filter(|b| want.contains(b)).collect::<Vec<_>>());
    }

    #[test]
    fn other_layouts() {
        let c = Config::default();
        // Full Bluetooth DualSense report: the USB one shifted by a byte.
        let mut r = vec![0x31, 0];
        r.extend_from_slice(&idle()[1..]);
        r[9] = 0x18;
        assert_eq!(on(&parse(DUALSENSE, true, &r).unwrap().snapshot(&c)), [Btn::X]);
        // Basic report; a DualShock 4's counter bits must not look like the mute button.
        let r = [1, 128, 128, 128, 128, 0x48, 0x02, 0xFC, 0, 255];
        let s = parse(DS4_V2, false, &r).unwrap().snapshot(&c);
        assert_eq!((on(&s), s.triggers), (vec![Btn::B, Btn::RB], [0.0, 1.0]));
        assert_eq!(parse(DUALSENSE, true, &r).unwrap(), parse(DS4_V2, false, &r).unwrap());
        // Full Bluetooth DualShock 4 report has two more header bytes.
        let mut b = vec![0x11, 0xC0, 0];
        b.extend_from_slice(&r[1..]);
        assert_eq!(parse(DS4_V2, true, &b).unwrap(), parse(DS4_V2, false, &r).unwrap());
        // Short, empty and unknown reports are ignored.
        for bad in [&[][..], &[1, 2, 3], &[0x77; 64]] {
            assert!(parse(DUALSENSE, false, bad).is_none());
        }
    }

    #[test]
    fn button_setup_codes_win() {
        let mut c = Config::default();
        c.extra_codes.insert(code_key(Btn::A), 2);
        let mut r = idle();
        r[8] = 0x48; // Circle, raw code 2
        let s = parse(DUALSENSE, false, &r).unwrap().snapshot(&c);
        assert!(on(&s).contains(&Btn::A));
    }

    /// Run by hand with a controller plugged in: cargo test --release reads_real_pad -- --ignored --nocapture
    #[test]
    #[ignore]
    fn reads_real_pad() {
        let d = DirectPads::start();
        std::thread::sleep(Duration::from_secs(4));
        let pads = d.pads(Vec::new());
        println!("{pads:?}");
        assert!(!pads.is_empty() && pads.iter().all(|p| p.input != Input::default()));
        // Once Windows lists it, it's dropped here at once and its reader stops.
        let ids: Vec<u16> = pads.iter().map(|p| p.product).collect();
        assert!(d.pads(ids.clone()).is_empty());
        std::thread::sleep(Duration::from_secs(1));
        assert!(d.pads(ids).is_empty() && lock(&d.0).open.is_empty());
    }
}
