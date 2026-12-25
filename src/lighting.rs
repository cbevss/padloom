//! Lights up PlayStation controllers while the virtual controller is on. Normally Steam or the game
//! sets the lightbar, but they can't see a hidden controller, so it would stay dark. Padloom is
//! allowed through HidHide, so it writes the light itself, over a cable or over Bluetooth.
//!
//! A configuration can also give the light a colour and an effect of its own: `colour_at` says
//! what an effect shows at a moment, and one thread writes it to the controllers.

use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::core::GUID;

/// Padloom violet.
pub const COLOUR: [u8; 3] = [0x7C, 0x6C, 0xFF];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pad {
    DualSense,
    Ds4,
}

/// Which controller a HID path belongs to, with its product ID. The first-version DualShock 4 (05C4) is skipped: it has
/// the same ID as Padloom's own virtual PS4 controller.
pub fn pad_kind(path: &str) -> Option<(Pad, u16)> {
    // USB paths say vid_054c&pid_0ce6; Bluetooth ones say vid&0002054c_pid&0ce6.
    let p = path.to_ascii_lowercase();
    if !p.contains("vid_054c") && !p.contains("054c_pid&") {
        return None;
    }
    [(Pad::DualSense, 0x0CE6), (Pad::DualSense, 0x0DF2), (Pad::Ds4, 0x09CC)].into_iter().find(|(_, id)| p.contains(&format!("pid_{id:04x}")) || p.contains(&format!("pid&{id:04x}")))
}

/// The checksum the controllers want on what is sent over Bluetooth.
fn crc32(bytes: impl Iterator<Item = u8>) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

/// How many milliseconds a DualShock 4 on Bluetooth waits between its reports. It is told with
/// everything that is written to it, so it has to be what the reading speed needs.
static EVERY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(4);

/// The wait for a reading speed. The controller takes 1 to 62.
fn wait_for(hz: u32) -> u8 {
    (1000 / hz.max(1)).clamp(1, 62) as u8
}

/// Padloom reads controllers this many times a second.
pub fn pace(hz: u32) {
    EVERY.store(wait_for(hz), std::sync::atomic::Ordering::Relaxed);
}

/// A report written for a cable, as it has to be sent over Bluetooth: the same settings two
/// bytes further in, behind a header, with a checksum on the end.
fn bluetooth(pad: &Pad, usb: &[u8]) -> Vec<u8> {
    static COUNT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let mut v = vec![0u8; 78];
    let body = match pad {
        Pad::DualSense => {
            // Each report carries the next number of sixteen, and a tag.
            (v[0], v[1], v[2]) = (0x31, COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) << 4, 0x10);
            47
        }
        Pad::Ds4 => {
            // "This is a full report with a checksum", and how many ms the controller waits between its own.
            (v[0], v[1]) = (0x11, 0xC0 | EVERY.load(std::sync::atomic::Ordering::Relaxed));
            31
        }
    };
    let n = body.min(usb.len().saturating_sub(1));
    v[3..3 + n].copy_from_slice(&usb[1..1 + n]);
    let crc = crc32(std::iter::once(0xA2).chain(v[..74].iter().copied()));
    v[74..].copy_from_slice(&crc.to_le_bytes());
    v
}

/// A report for a controller whose reports are `len` long. `build` writes it for a cable, given
/// the length to make it; a controller on Bluetooth, whose reports are longer, gets that wrapped.
pub fn framed(pad: &Pad, len: usize, build: impl FnOnce(usize) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    if len <= 64 {
        return build(len);
    }
    build(match pad {
        Pad::DualSense => 48,
        Pad::Ds4 => 32,
    })
    .map(|usb| bluetooth(pad, &usb))
}

/// Writes a report. Over Bluetooth some drivers want it filled out to the full length.
pub fn send(handle: &Handle, report: &[u8], len: usize) -> bool {
    handle.write(report) || (len > report.len() && handle.write(&[report, &vec![0u8; len - report.len()][..]].concat()))
}

/// The USB output report that sets the lightbar and player light, or None if `len` isn't USB.
/// `setup` also ends the controller's own start-up light; it is sent now and then, not with
/// every step of an effect.
fn report(pad: &Pad, len: usize, colour: [u8; 3], setup: bool, players: u8) -> Option<Vec<u8>> {
    let [r, g, b] = colour;
    match pad {
        Pad::DualSense if len == 48 || len == 64 => {
            let mut v = vec![0u8; len];
            v[0] = 0x02;
            v[2] = 0x04 | 0x10; // lightbar + player lights
            if setup {
                v[39] = 0x02; // lightbar setup
                v[42] = 0x02; // end the start-up light so ours shows
            }
            v[43] = 0x00; // full brightness
            v[44] = players; // the five player lights, one bit each
            v[45] = r;
            v[46] = g;
            v[47] = b;
            Some(v)
        }
        Pad::Ds4 if len == 32 || len == 64 => {
            let mut v = vec![0u8; len];
            v[0] = 0x05;
            v[1] = 0x02; // lightbar
            v[6] = r;
            v[7] = g;
            v[8] = b;
            Some(v)
        }
        _ => None,
    }
}

pub fn hid_paths() -> Vec<String> {
    let mut guid = GUID::from_u128(0);
    unsafe { HidD_GetHidGuid(&mut guid) };
    interface_paths(&guid)
}

/// Paths of every connected device with this interface.
pub fn interface_paths(guid: &GUID) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return out;
        }
        let mut i = 0;
        loop {
            let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), guid, i, &mut data) == 0 {
                break;
            }
            i += 1;
            let mut need = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &data, std::ptr::null_mut(), 0, &mut need, std::ptr::null_mut());
            if need == 0 {
                continue;
            }
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, detail, need, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                continue;
            }
            let p = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
            let n = (0..).take_while(|&k| *p.add(k) != 0).count();
            out.push(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// An open device, closed when dropped.
pub struct Handle(HANDLE);
// A device handle can be used from any thread.
unsafe impl Send for Handle {}

impl Handle {
    fn open(path: &str) -> Option<Handle> {
        Self::open_with(path, 0)
    }

    /// For `control` only.
    pub fn open_overlapped(path: &str) -> Option<Handle> {
        Self::open_with(path, FILE_FLAG_OVERLAPPED)
    }

    fn open_with(path: &str, flags: u32) -> Option<Handle> {
        let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
        let h = unsafe { CreateFileW(wide.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, flags, std::ptr::null_mut()) };
        (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
    }

    /// Sends a driver request that may take forever to be answered, and puts the answer in `buf`.
    /// Returns whether it worked, or Err once `keep_waiting` says to give up.
    pub fn control(&self, code: u32, buf: &mut [u8], keep_waiting: impl Fn() -> bool) -> Result<bool, ()> {
        unsafe {
            let event = Handle(CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()));
            if event.0.is_null() {
                return Ok(false);
            }
            let mut o: OVERLAPPED = std::mem::zeroed();
            o.hEvent = event.0;
            let (p, len) = (buf.as_mut_ptr().cast(), buf.len() as u32);
            if DeviceIoControl(self.0, code, p, len, p, len, std::ptr::null_mut(), &mut o) == 0 && GetLastError() != ERROR_IO_PENDING {
                return Ok(false);
            }
            let mut wanted = true;
            while WaitForSingleObject(event.0, 250) == WAIT_TIMEOUT {
                if !keep_waiting() {
                    wanted = false;
                    CancelIoEx(self.0, &o);
                    break;
                }
            }
            // The driver may write to `buf` until this returns.
            let mut got = 0u32;
            let ok = GetOverlappedResult(self.0, &o, &mut got, 1) != 0;
            if wanted { Ok(ok) } else { Err(()) }
        }
    }

    pub fn write(&self, data: &[u8]) -> bool {
        let mut wrote = 0u32;
        unsafe { WriteFile(self.0, data.as_ptr(), data.len() as u32, &mut wrote, std::ptr::null_mut()) != 0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Opens a HID device for writing, with the length of its output reports.
pub fn open_output(path: &str) -> Option<(Handle, usize)> {
    let h = Handle::open(path)?;
    unsafe {
        let mut pre = 0isize;
        if HidD_GetPreparsedData(h.0, &mut pre) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let ok = HidP_GetCaps(pre, &mut caps) == HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(pre);
        ok.then_some((h, caps.OutputReportByteLength as usize))
    }
}

/// Sets the light on every connected PlayStation controller to a colour. Returns how many were lit.
#[cfg(test)]
pub fn light_all(colour: [u8; 3]) -> usize {
    let lit = |path: &String, pad: &Pad| open_output(path).is_some_and(|(h, len)| framed(pad, len, |n| report(pad, n, colour, true, MIDDLE)).is_some_and(|r| send(&h, &r, len)));
    hid_paths().iter().filter_map(|p| pad_kind(p).map(|(k, _)| (p, k))).filter(|(p, k)| lit(p, k)).count()
}

// ---- Effects ----

use crate::model::{LightFx, LightMode};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What an effect can react to.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    /// Seconds since a button was last pressed.
    pub since_press: f32,
    pub triggers: [f32; 2],
    /// The left stick, +y up.
    pub stick: [f32; 2],
    /// How loud the PC is, 0 to 1.
    pub sound: f32,
    /// The screen's colour.
    pub screen: [u8; 3],
    /// The controller's battery, in per cent.
    pub battery: Option<u8>,
}

impl Default for Live {
    fn default() -> Self {
        Self { since_press: 1e6, triggers: [0.0; 2], stick: [0.0; 2], sound: 0.0, screen: [0; 3], battery: None }
    }
}

impl Live {
    /// Made-up input for showing an effect on screen: a button every second and a half, a
    /// trigger squeezed and let go, the stick going round, a beat, and a battery running down.
    pub fn demo(t: f64) -> Live {
        let wave = |period: f64| (0.5 - 0.5 * ((t / period).fract() * std::f64::consts::TAU).cos()) as f32;
        let a = (t / 4.0).fract() * std::f64::consts::TAU;
        let beat = (1.0 - (t / 0.5).fract() as f32 * 1.6).max(0.0);
        Live {
            since_press: (t % 1.5) as f32,
            triggers: [wave(3.0), 0.0],
            stick: [a.cos() as f32, a.sin() as f32],
            sound: (beat * (0.6 + 0.4 * noise(t * 2.0))).clamp(0.0, 1.0),
            screen: hsv((t / 9.0).fract() as f32, 0.7, 0.9),
            battery: Some((100.0 * (1.0 - (t / 10.0).fract())) as u8),
        }
    }
}

fn mix(a: [u8; 3], b: [u8; 3], k: f32) -> [u8; 3] {
    let k = k.clamp(0.0, 1.0);
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * k).round() as u8)
}

fn dim(c: [u8; 3], k: f32) -> [u8; 3] {
    mix([0; 3], c, k)
}

/// Hue, saturation and value, each 0 to 1, as a colour.
pub fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let (i, f) = (h.floor() as i32, h.fract());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8]
}

/// A number from 0 to 1 that is always the same for the same `n`.
fn chance(n: i64) -> f32 {
    let mut x = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// A number from 0 to 1 that wanders smoothly as `x` grows.
fn noise(x: f64) -> f32 {
    let (i, f) = (x.floor() as i64, x.fract() as f32);
    let k = f * f * (3.0 - 2.0 * f);
    chance(i) + (chance(i + 1) - chance(i)) * k
}

/// A place in a ring of colours: 0 and 1 are both the first.
fn ring(stops: &[[u8; 3]], at: f32) -> [u8; 3] {
    let x = at.rem_euclid(1.0) * stops.len() as f32;
    let i = (x.floor() as usize).min(stops.len() - 1);
    mix(stops[i], stops[(i + 1) % stops.len()], x.fract())
}

/// The middle player light alone, as a controller shows for player one.
const MIDDLE: u8 = 0x04;

/// The player lights for a colour: none for black, up to all five for a colour at full
/// strength, always even on both sides.
pub fn players_for(colour: [u8; 3]) -> u8 {
    const STEPS: [u8; 6] = [0x00, 0x04, 0x0A, 0x15, 0x1B, 0x1F];
    let level = *colour.iter().max().unwrap_or(&0) as f32 / 255.0;
    STEPS[(level * 5.0).round() as usize]
}

/// Nothing flashes more often than this many seconds apart, whatever the speed: quicker than
/// three times a second is the kind of flashing that can set off a seizure.
const FLASH: f64 = 0.34;

/// The colour an effect shows `t` seconds in.
pub fn colour_at(base: [u8; 3], fx: &LightFx, t: f64, live: &Live) -> [u8; 3] {
    let f = fx.rate() as f64;
    // Where in a cycle of this many seconds it is, and the same as a swell from 0 up to 1 and back.
    let turn = |period: f64| (t * f / period).fract() as f32;
    let swell = |period: f64| 0.5 - 0.5 * (turn(period) * std::f32::consts::TAU).cos();
    let flash = |period: f64| (t / (period / f).max(FLASH)).fract() as f32;
    let c = match fx.mode {
        LightMode::Solid => base,
        LightMode::Breathing => dim(base, 0.06 + 0.94 * swell(4.0).powf(1.5)),
        LightMode::Heartbeat => {
            let p = turn(1.3);
            let beat = |from: f32| (1.0 - ((p - from) / 0.13 - 1.0).abs()).max(0.0);
            dim(base, 0.1 + 0.9 * beat(0.0).max(beat(0.26) * 0.8))
        }
        LightMode::Strobe => if flash(0.6) < 0.5 { base } else { [0; 3] },
        LightMode::Rainbow => hsv(turn(6.0), 1.0, 1.0),
        LightMode::Shift => mix(base, fx.second, swell(5.0)),
        LightMode::Swap => if flash(3.0) < 0.5 { base } else { fx.second },
        LightMode::Disco => hsv(chance((t / (0.5 / f).max(FLASH)).floor() as i64), 1.0, 1.0),
        LightMode::Candle => dim(base, 0.5 + 0.35 * noise(t * f * 5.0) + 0.15 * noise(t * f * 13.0)),
        LightMode::Fire => {
            let heat = 0.7 * noise(t * f * 4.0) + 0.3 * noise(t * f * 11.0);
            dim(mix(mix([0xC0, 0x18, 0x00], [0xFF, 0x60, 0x00], heat * 2.0), [0xFF, 0xC0, 0x30], heat * 2.0 - 1.0), 0.55 + 0.45 * heat)
        }
        LightMode::Police => {
            // Two blinks of red, then two of blue.
            let p = (t / (2.0 / f).max(FLASH * 4.0)).fract() as f32;
            let lit = (p * 4.0).fract() < 0.55;
            match (lit, p < 0.5) {
                (false, _) => [0; 3],
                (true, true) => [0xFF, 0x00, 0x10],
                (true, false) => [0x00, 0x20, 0xFF],
            }
        }
        LightMode::Sparkle => {
            let n = noise(t * f * 6.0);
            mix(dim(base, 0.3), fx.second, ((n - 0.68) / 0.2).clamp(0.0, 1.0))
        }
        LightMode::Storm => {
            // Some stretches have a strike, at a moment of their own; it dies away with a flicker.
            let len = (1.6 / f).max(FLASH * 2.0);
            let (n, into) = ((t / len).floor() as i64, (t / len).fract() * len);
            let since = into - chance(n ^ 0x5bd1) as f64 * len * 0.5;
            let strike = if chance(n) > 0.4 && since >= 0.0 { ((-since * 7.0).exp() as f32) * (0.75 + 0.25 * noise(t * 40.0)) } else { 0.0 };
            mix(dim(base, 0.12), [0xFF, 0xFF, 0xFF], strike)
        }
        LightMode::Aurora => dim(ring(&[[0x20, 0xE0, 0x80], [0x10, 0xC0, 0xC0], [0x30, 0x60, 0xFF], [0x90, 0x40, 0xF0]], turn(16.0) + 0.15 * noise(t * f * 0.5)), 0.65 + 0.35 * noise(t * f * 0.8)),
        LightMode::Ocean => dim(ring(&[[0x00, 0x30, 0xC0], [0x00, 0x90, 0xE0], [0x20, 0xE0, 0xD0], [0x00, 0x90, 0xE0]], turn(12.0)), 0.7 + 0.3 * swell(3.0)),
        LightMode::Sunset => ring(&[[0xFF, 0x80, 0x10], [0xFF, 0x30, 0x60], [0x80, 0x20, 0xC0], [0xFF, 0x30, 0x60]], turn(16.0)),
        LightMode::Reactive => mix(base, fx.second, (-live.since_press * 4.0 * f as f32).exp()),
        LightMode::Triggers => mix(base, fx.second, live.triggers[0].max(live.triggers[1])),
        LightMode::Stick => {
            let [x, y] = live.stick;
            let far = x.hypot(y).min(1.0);
            mix(base, hsv(y.atan2(x) / std::f32::consts::TAU, 1.0, 1.0), (far - 0.15) / 0.5)
        }
        LightMode::Music => dim(base, 0.06 + 0.94 * live.sound),
        LightMode::Screen => live.screen,
        LightMode::Battery => live.battery.map_or(base, |p| hsv(p.min(100) as f32 / 100.0 / 3.0, 1.0, 1.0)),
    };
    dim(c, fx.brightness.clamp(10, 100) as f32 / 100.0)
}

/// What the light bars should be showing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Show {
    pub base: [u8; 3],
    pub fx: LightFx,
    /// A controller's battery is low: pulse red instead.
    pub low: bool,
}

struct Wanted {
    show: Option<Show>,
    pressed: Option<Instant>,
    triggers: [f32; 2],
    stick: [f32; 2],
    running: bool,
}

static WANTED: Mutex<Wanted> = Mutex::new(Wanted { show: None, pressed: None, triggers: [0.0; 2], stick: [0.0; 2], running: false });

fn wanted() -> std::sync::MutexGuard<'static, Wanted> {
    WANTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Says what the light bars should show, or None to leave them alone. Call as often as you like.
pub fn show(show: Option<Show>) {
    let mut w = wanted();
    w.show = show;
    if show.is_some() && !w.running {
        w.running = true;
        std::thread::spawn(run);
    }
}

/// What the first controller is doing, for the effects that react to it.
pub fn feed(pressed: bool, triggers: [f32; 2], stick: [f32; 2]) {
    let mut w = wanted();
    if pressed {
        w.pressed = Some(Instant::now());
    }
    w.triggers = triggers;
    w.stick = stick;
}

struct Lit {
    path: String,
    pad: Pad,
    handle: Handle,
    len: usize,
}

/// Writes the light to every PlayStation controller: thirty times a second while an effect
/// moves, and otherwise when the colour changes and every few seconds, which also lights a
/// controller plugged in since.
fn run() {
    let began = Instant::now();
    let long_ago = began - Duration::from_secs(60);
    let mut pads: Vec<Lit> = Vec::new();
    let (mut looked, mut set_up, mut heard, mut seen, mut charged) = (long_ago, long_ago, long_ago, long_ago, long_ago);
    let mut sent: Option<[u8; 3]> = None;
    let mut meter: Option<Meter> = None;
    let mut live = Live::default();
    loop {
        let (show, pressed, triggers, stick) = {
            let w = wanted();
            (w.show, w.pressed, w.triggers, w.stick)
        };
        let Some(show) = show else {
            pads.clear();
            meter = None;
            sent = None;
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let now = Instant::now();
        if now.duration_since(looked) >= Duration::from_secs(2) {
            looked = now;
            let found: Vec<(String, Pad)> = hid_paths().into_iter().filter_map(|p| pad_kind(&p).map(|(k, _)| (p, k))).collect();
            pads.retain(|l| found.iter().any(|(p, _)| *p == l.path));
            for (path, pad) in found {
                if pads.iter().all(|l| l.path != path) {
                    if let Some((handle, len)) = open_output(&path) {
                        pads.push(Lit { path, pad, handle, len });
                        // A new arrival gets the whole thing at once.
                        sent = None;
                        set_up = long_ago;
                    }
                }
            }
        }
        let mode = show.fx.mode;
        live.since_press = pressed.map_or(1e6, |p| now.duration_since(p).as_secs_f32());
        live.triggers = triggers;
        live.stick = stick;
        if mode == LightMode::Music && !show.low {
            if meter.is_none() || now.duration_since(heard) >= Duration::from_secs(5) {
                // Asked for again now and then, in case the sound moved to another device.
                heard = now;
                meter = Meter::open();
            }
            let peak = meter.as_ref().map_or(0.0, Meter::peak).sqrt();
            live.sound = peak.max(live.sound * 0.86);
        } else {
            meter = None;
        }
        if mode == LightMode::Screen && now.duration_since(seen) >= Duration::from_millis(100) {
            seen = now;
            if let Some(c) = screen_colour() {
                live.screen = mix(live.screen, c, 0.35);
            }
        }
        if mode == LightMode::Battery && now.duration_since(charged) >= Duration::from_secs(2) {
            charged = now;
            live.battery = crate::battery::snapshot().devices.iter().filter(|d| d.connected && d.kind == crate::battery::Kind::Gamepad).filter_map(|d| d.percent()).min();
        }
        let t = now.duration_since(began).as_secs_f64();
        let colour = if show.low {
            if (t / 0.7) as u64 % 2 == 0 { [0xFF, 0x30, 0x30] } else { [0x30, 0x04, 0x04] }
        } else {
            colour_at(show.base, &show.fx, t, &live)
        };
        let setup = now.duration_since(set_up) >= Duration::from_secs(3);
        if setup || sent != Some(colour) {
            let players = if show.fx.player_lights && !show.low { players_for(colour) } else { MIDDLE };
            pads.retain(|l| framed(&l.pad, l.len, |n| report(&l.pad, n, colour, setup, players)).is_none_or(|r| send(&l.handle, &r, l.len)));
            sent = Some(colour);
            if setup {
                set_up = now;
            }
        }
        std::thread::sleep(Duration::from_millis(if show.low || mode != LightMode::Solid { 33 } else { 120 }));
    }
}

/// How loud the PC's sound is right now.
struct Meter(windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation);

impl Meter {
    fn open() -> Option<Meter> {
        use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
        use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            device.Activate(CLSCTX_ALL, None).ok().map(Meter)
        }
    }

    fn peak(&self) -> f32 {
        unsafe { self.0.GetPeakValue().unwrap_or(0.0).clamp(0.0, 1.0) }
    }
}

/// The colour of the main screen as a whole: a few hundred points of it, with the vivid ones
/// counting for more, made bright enough to see on a light bar.
fn screen_colour() -> Option<[u8; 3]> {
    use windows::Win32::Graphics::Gdi::*;
    const W: i32 = 32;
    const H: i32 = 18;
    let mut px = vec![0u8; (W * H * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, W, H);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, COLORONCOLOR);
        let copied = StretchBlt(mem, 0, 0, W, H, Some(screen), 0, 0, GetDeviceCaps(Some(screen), HORZRES), GetDeviceCaps(Some(screen), VERTRES), SRCCOPY).as_bool();
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: W, biHeight: -H, biPlanes: 1, biBitCount: 32, ..Default::default() };
        SelectObject(mem, old);
        let rows = GetDIBits(mem, bmp, 0, H as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !copied || rows == 0 {
            return None;
        }
    }
    Some(vivid(px.chunks_exact(4).map(|p| [p[2], p[1], p[0]])))
}

/// One colour for many: their average, leaning towards the colourful ones, then turned up.
fn vivid(points: impl Iterator<Item = [u8; 3]>) -> [u8; 3] {
    let (mut sum, mut weight) = ([0f32; 3], 0f32);
    for p in points {
        let (hi, lo) = (*p.iter().max().unwrap_or(&0) as f32, *p.iter().min().unwrap_or(&0) as f32);
        let w = 0.05 + (hi - lo) / 255.0;
        for i in 0..3 {
            sum[i] += p[i] as f32 * w;
        }
        weight += w;
    }
    if weight <= 0.0 {
        return [0; 3];
    }
    let avg = sum.map(|s| s / weight);
    let (hi, lo) = (avg.iter().cloned().fold(0.0, f32::max), avg.iter().cloned().fold(255.0, f32::min));
    if hi < 8.0 {
        return [0; 3];
    }
    // Pull the colour away from grey and lift it to at least half brightness.
    let lift = (hi.max(128.0)) / hi;
    avg.map(|v| (((v - lo * 0.6) * hi / (hi - lo * 0.6).max(1.0)) * lift).clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_real_pads_only() {
        assert_eq!(pad_kind(r"\\?\hid#vid_054c&pid_0ce6&mi_03#8&e7e10de&0&0000#{4d1e55b2}"), Some((Pad::DualSense, 0x0CE6)));
        assert_eq!(pad_kind(r"\\?\hid#vid_054c&pid_05c4#2&18dd2c13#{4d1e55b2}"), None);
        assert_eq!(pad_kind(r"\\?\hid#vid_045e&pid_02ea#x"), None);
        let r = report(&Pad::DualSense, 48, COLOUR, true, MIDDLE).unwrap();
        assert_eq!((r[0], r[45], r[46], r[47]), (0x02, 0x7C, 0x6C, 0xFF));
        assert_eq!((r[39], r[42]), (0x02, 0x02));
        let step = report(&Pad::DualSense, 48, COLOUR, false, MIDDLE).unwrap();
        assert_eq!((step[39], step[42], step[45]), (0, 0, 0x7C), "a step of an effect only sets the colour");
        assert!(report(&Pad::DualSense, 547, COLOUR, true, MIDDLE).is_none(), "that length is Bluetooth's, which is framed");
    }

    #[test]
    fn bluetooth_pads_are_found_and_get_a_framed_report() {
        assert_eq!(pad_kind(r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0ce6#9&2d1ab8a8&0&0000#{4d1e55b2}"), Some((Pad::DualSense, 0x0CE6)));
        assert_eq!(pad_kind(r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&09cc#9&2d1ab8a8&0&0000#{4d1e55b2}"), Some((Pad::Ds4, 0x09CC)));
        // The usual check value of this checksum.
        assert_eq!(crc32(b"123456789".iter().copied()), 0xCBF4_3926);

        let r = framed(&Pad::DualSense, 547, |n| report(&Pad::DualSense, n, COLOUR, true, 0x1F)).unwrap();
        assert_eq!((r.len(), r[0], r[1] & 0x0F, r[2]), (78, 0x31, 0, 0x10));
        // The cable's settings, two bytes further in.
        assert_eq!((r[4], r[41], r[46], r[47], r[48], r[49]), (0x04 | 0x10, 0x02, 0x1F, 0x7C, 0x6C, 0xFF));
        assert_eq!(r[74..], crc32(std::iter::once(0xA2).chain(r[..74].iter().copied())).to_le_bytes());

        let d = framed(&Pad::Ds4, 547, |n| report(&Pad::Ds4, n, COLOUR, true, MIDDLE)).unwrap();
        assert_eq!((d.len(), d[0], d[1], d[3], d[8], d[9], d[10]), (78, 0x11, 0xC4, 0x02, 0x7C, 0x6C, 0xFF));
        assert_eq!(d[74..], crc32(std::iter::once(0xA2).chain(d[..74].iter().copied())).to_le_bytes());
        // On a cable nothing is wrapped.
        assert_eq!(framed(&Pad::DualSense, 48, |n| report(&Pad::DualSense, n, COLOUR, true, MIDDLE)).unwrap().len(), 48);
    }

    #[test]
    fn a_ps4_controller_on_bluetooth_keeps_up_with_the_reading_speed() {
        assert_eq!([125, 250, 500, 1000, 0].map(wait_for), [8, 4, 2, 1, 62]);
    }

    #[test]
    fn player_lights_fill_up_with_the_colour() {
        assert_eq!(players_for([0, 0, 0]), 0x00);
        assert_eq!(players_for([40, 0, 60]), 0x04);
        assert_eq!(players_for([0, 150, 20]), 0x15);
        assert_eq!(players_for([255, 10, 10]), 0x1F);
    }

    fn fx(mode: LightMode) -> LightFx {
        LightFx { mode, ..LightFx::default() }
    }

    #[test]
    fn a_solid_light_is_its_colour_and_brightness_dims_it() {
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Solid), 12.3, &Live::default()), COLOUR);
        let half = LightFx { brightness: 50, ..LightFx::default() };
        assert_eq!(colour_at([200, 100, 0], &half, 0.0, &Live::default()), [100, 50, 0]);
    }

    #[test]
    fn every_effect_gives_a_colour_at_any_time_and_speed() {
        for mode in LightMode::ALL {
            for speed in [1, 5, 10] {
                let f = LightFx { mode, speed, ..LightFx::default() };
                let seen: std::collections::BTreeSet<[u8; 3]> = (0..4000).map(|i| colour_at(COLOUR, &f, i as f64 * 0.01, &Live::demo(i as f64 * 0.01))).collect();
                assert_eq!(seen.len() > 1, mode != LightMode::Solid, "{mode:?} at speed {speed}");
            }
        }
    }

    #[test]
    fn nothing_flashes_more_than_three_times_a_second() {
        for mode in [LightMode::Strobe, LightMode::Police, LightMode::Swap, LightMode::Disco] {
            let f = LightFx { mode, speed: 10, ..LightFx::default() };
            let (mut changes, mut last) = (0, colour_at(COLOUR, &f, 0.0, &Live::default()));
            for i in 1..10_000 {
                let c = colour_at(COLOUR, &f, i as f64 * 0.001, &Live::default());
                if c != last {
                    changes += 1;
                    last = c;
                }
            }
            // Ten seconds: a flash is a change to and a change back.
            assert!(changes <= 60, "{mode:?} changed {changes} times in ten seconds");
        }
    }

    #[test]
    fn effects_follow_what_they_watch() {
        let live = |f: fn(&mut Live)| {
            let mut l = Live::default();
            f(&mut l);
            l
        };
        let second = LightFx::default().second;
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Reactive), 0.0, &live(|l| l.since_press = 0.0)), second);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Reactive), 0.0, &Live::default()), COLOUR);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Triggers), 0.0, &live(|l| l.triggers = [0.0, 1.0])), second);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Stick), 0.0, &Live::default()), COLOUR);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Stick), 0.0, &live(|l| l.stick = [1.0, 0.0])), [255, 0, 0]);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Battery), 0.0, &live(|l| l.battery = Some(100))), [0, 255, 0]);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Battery), 0.0, &live(|l| l.battery = Some(0))), [255, 0, 0]);
        assert_eq!(colour_at(COLOUR, &fx(LightMode::Screen), 0.0, &live(|l| l.screen = [1, 2, 3])), [1, 2, 3]);
        let quiet = colour_at(COLOUR, &fx(LightMode::Music), 0.0, &Live::default());
        let loud = colour_at(COLOUR, &fx(LightMode::Music), 0.0, &live(|l| l.sound = 1.0));
        assert!(quiet[2] < 30 && loud == COLOUR);
    }

    #[test]
    fn the_screen_colour_leans_to_what_is_colourful() {
        let grey_with_red = std::iter::repeat_n([90, 90, 90], 300).chain(std::iter::repeat_n([220, 20, 20], 100));
        let [r, g, b] = vivid(grey_with_red);
        assert!(r > 180 && g < r / 2 && b < r / 2, "{r} {g} {b}");
        assert_eq!(vivid(std::iter::repeat_n([0, 0, 0], 50)), [0; 3]);
    }
}

#[cfg(test)]
mod hardware {
    /// Run by hand with a controller plugged in: cargo test --release lights_real_pad -- --ignored
    #[test]
    #[ignore]
    fn lights_real_pad() {
        for p in super::hid_paths().iter().filter(|p| p.to_ascii_lowercase().contains("vid_054c")) {
            println!("{p} -> {:?}", super::pad_kind(p));
        }
        println!("lit {}", super::light_all(super::COLOUR));
    }

    /// Run by hand: cargo test reads_screen_and_sound -- --ignored --nocapture
    #[test]
    #[ignore]
    fn reads_screen_and_sound() {
        println!("screen {:?}", super::screen_colour().expect("a screen colour"));
        let meter = super::Meter::open().expect("a sound meter");
        println!("sound {}", meter.peak());
    }
}
