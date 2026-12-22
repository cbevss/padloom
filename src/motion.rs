//! The motion sensor of PlayStation controllers, for motion aiming. Windows hands out a
//! controller's buttons and sticks but not how it is being turned, so Padloom reads that from the
//! controller's own reports, here, and only while a set that aims by motion is in use.

use crate::hidpad;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What one controller has turned by since it was last asked, in degrees: aiming up, turning
/// right, and rolling to the right.
#[derive(Default)]
struct Turned {
    by: [f32; 3],
    /// The newest speeds, in degrees a second, for the page to show.
    speed: [f32; 3],
    at: Option<Instant>,
}

static WANTED_AT: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static PADS: Mutex<Option<HashMap<u16, Turned>>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<HashMap<u16, Turned>>> {
    PADS.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Says the sensor is wanted for the next little while. Reading stops by itself once nothing asks.
pub fn want() {
    WANTED_AT.store(now_ms(), Ordering::Relaxed);
    if !RUNNING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-motion".into()).spawn(scan);
    }
}

fn wanted() -> bool {
    let at = WANTED_AT.load(Ordering::Relaxed);
    at != 0 && now_ms().saturating_sub(at) < 3000
}

/// How far the controller with this product ID turned since the last call. Zero when it has no
/// sensor Padloom can read, or isn't connected.
pub fn take(product: u16) -> [f32; 3] {
    lock().as_mut().and_then(|m| m.get_mut(&product)).map(|t| std::mem::take(&mut t.by)).unwrap_or_default()
}

/// The newest turning speeds of any controller being read, in degrees a second, or None when no
/// controller with a sensor is being read.
pub fn speed() -> Option<[f32; 3]> {
    lock().as_ref()?.values().filter(|t| t.at.is_some_and(|a| a.elapsed() < Duration::from_millis(500))).map(|t| t.speed).next()
}

fn scan() {
    let mut open: Vec<String> = Vec::new();
    let done = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    while wanted() {
        open.retain(|p| !done.lock().unwrap_or_else(|e| e.into_inner()).contains(p));
        done.lock().unwrap_or_else(|e| e.into_inner()).clear();
        for path in crate::lighting::hid_paths() {
            let Some(product) = hidpad::product(&path) else { continue };
            if open.contains(&path) {
                continue;
            }
            let Some(h) = hidpad::open(&path) else { continue };
            open.push(path.clone());
            let done = done.clone();
            let _ = std::thread::Builder::new().name("padloom-motion-read".into()).spawn(move || {
                read(h, &path, product);
                done.lock().unwrap_or_else(|e| e.into_inner()).push(path);
            });
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    *lock() = None;
    RUNNING.store(false, Ordering::Release);
}

/// Works out a sensor's resting error: while the controller lies still its speeds should read
/// zero, and whatever they read instead is taken off from then on.
#[derive(Default)]
pub(crate) struct Rest {
    sum: [f32; 3],
    low: [f32; 3],
    high: [f32; 3],
    n: u32,
    pub off: [f32; 3],
}

impl Rest {
    pub fn feed(&mut self, v: [f32; 3]) {
        if self.n == 0 {
            (self.low, self.high) = (v, v);
        }
        for i in 0..3 {
            self.sum[i] += v[i];
            self.low[i] = self.low[i].min(v[i]);
            self.high[i] = self.high[i].max(v[i]);
        }
        self.n += 1;
        // A stretch of readings that barely differ is the controller lying still.
        let moved = (0..3).any(|i| self.high[i] - self.low[i] > 1.2);
        if moved {
            *self = Self { off: self.off, ..Default::default() };
        } else if self.n >= 250 {
            self.off = self.sum.map(|s| s / self.n as f32);
            *self = Self { off: self.off, ..Default::default() };
        }
    }
}

fn read(h: hidpad::Handle, path: &str, product: u16) {
    let bluetooth = !path.to_ascii_lowercase().contains("vid_054c");
    let mut buf = [0u8; 1024];
    let mut rest = Rest::default();
    let mut last: Option<Instant> = None;
    while wanted() {
        let Some(n) = h.read(&mut buf) else { break };
        let Some(raw) = hidpad::gyro(product, bluetooth, &buf[..n]) else { continue };
        let now = Instant::now();
        let dt = last.map_or(0.0, |l| now.duration_since(l).as_secs_f32()).min(0.05);
        last = Some(now);
        rest.feed(raw);
        let v = [raw[0] - rest.off[0], raw[1] - rest.off[1], raw[2] - rest.off[2]];
        let mut pads = lock();
        let t = pads.get_or_insert_with(HashMap::new).entry(product).or_default();
        t.speed = v;
        t.at = Some(now);
        for i in 0..3 {
            // Never let a controller nobody is asking about pile up a huge turn.
            t.by[i] = (t.by[i] + v[i] * dt).clamp(-720.0, 720.0);
        }
    }
    if let Some(m) = lock().as_mut() {
        m.remove(&product);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_sensors_error_is_learned_and_a_moving_ones_is_not() {
        let mut r = Rest::default();
        for i in 0..300 {
            r.feed([0.5 + (i % 2) as f32 * 0.1, -0.3, 0.0]);
        }
        assert!((r.off[0] - 0.55).abs() < 0.01 && (r.off[1] + 0.3).abs() < 0.01, "{:?}", r.off);
        let was = r.off;
        for i in 0..300 {
            r.feed([40.0 + i as f32, 0.0, 0.0]);
        }
        assert_eq!(r.off, was);
    }
}
