//! The DualSense's orange mute light. On a PS5 the console switches it on and off as the mute
//! button is pressed; on a PC nothing does, and the controller doesn't report it either. So
//! Padloom keeps the state itself: each press of the mute button flips it, the controller's
//! light is set to match (over USB; Bluetooth needs a checksum, so there only the picture
//! shows it), and the picture shows the button lit while it is on.
//!
//! The state is kept in a small file, so it is remembered from one run to the next: someone
//! still muted on Discord after a restart finds the light still on. The engine owns the state;
//! the overlay runs as another program and reads the file.

use crate::lighting::{self, Pad};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
/// This program runs the engine, so it decides the state.
static OWNER: AtomicBool = AtomicBool::new(false);

fn file() -> PathBuf {
    crate::storage::root().join("mute-light")
}

/// The USB output report that sets only the mute light, or None if `len` isn't USB.
fn report(len: usize, on: bool) -> Option<Vec<u8>> {
    if len != 48 && len != 64 {
        return None;
    }
    let mut v = vec![0u8; len];
    v[0] = 0x02;
    v[2] = 0x01; // the mute light is ours to set; nothing else in the report is marked
    v[9] = on as u8;
    Some(v)
}

/// Sets the light on every DualSense on a cable. Returns how many took it.
fn write_all(on: bool) -> usize {
    lighting::hid_paths()
        .iter()
        .filter(|p| matches!(lighting::pad_kind(p), Some((Pad::DualSense, _))))
        .filter(|p| lighting::open_output(p).is_some_and(|(h, len)| report(len, on).is_some_and(|r| h.write(&r))))
        .count()
}

fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
    if cfg!(test) {
        return;
    }
    // Off the engine's thread: a controller can be slow to take a write.
    let _ = std::thread::Builder::new().name("padloom-mute-light".into()).spawn(move || {
        let _ = std::fs::write(file(), if on { "1" } else { "0" });
        write_all(on);
    });
}

/// Called once by the engine as it starts: the light is as it was left last time.
pub fn start() {
    OWNER.store(true, Ordering::Relaxed);
    ON.store(std::fs::read_to_string(file()).is_ok_and(|s| s.trim() == "1"), Ordering::Relaxed);
}

/// How often a light that is on is set again. A controller forgets it when it is switched off
/// or unplugged, so this is what lights it after a restart or a replug.
const AGAIN_EVERY: Duration = Duration::from_secs(3);

/// Told every tick whether a DualSense's mute button is down: each new press flips the light.
pub fn pressed(held: bool) {
    if held && !HELD.swap(held, Ordering::Relaxed) {
        set(!ON.load(Ordering::Relaxed));
    } else if !held {
        HELD.store(false, Ordering::Relaxed);
    }
    if cfg!(test) || !ON.load(Ordering::Relaxed) {
        return;
    }
    static AGAIN: Mutex<Option<Instant>> = Mutex::new(None);
    static BUSY: AtomicBool = AtomicBool::new(false);
    let mut again = AGAIN.lock().unwrap_or_else(|e| e.into_inner());
    if again.is_none_or(|t| t.elapsed() >= AGAIN_EVERY) && !BUSY.swap(true, Ordering::AcqRel) {
        *again = Some(Instant::now());
        let _ = std::thread::Builder::new().name("padloom-mute-light".into()).spawn(|| {
            // Only if it is still on by the time this runs.
            if ON.load(Ordering::Relaxed) {
                write_all(true);
            }
            BUSY.store(false, Ordering::Release);
        });
    }
}

/// Whether the mute light is on.
pub fn on() -> bool {
    // Dev aid: PADLOOM_SNAPSHOT_MUTE shows the light on in a snapshot.
    static FORCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *FORCED.get_or_init(|| std::env::var_os("PADLOOM_SNAPSHOT_MUTE").is_some()) {
        return true;
    }
    if OWNER.load(Ordering::Relaxed) || cfg!(test) {
        return ON.load(Ordering::Relaxed);
    }
    // Another program (the overlay): the engine's file says, looked at a few times a second.
    static SEEN: Mutex<Option<Instant>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
        *seen = Some(Instant::now());
        ON.store(std::fs::read_to_string(file()).is_ok_and(|s| s.trim() == "1"), Ordering::Relaxed);
    }
    ON.load(Ordering::Relaxed)
}

/// Dev aid (--mute-light on|off): sets the light on a connected DualSense and says how many took it.
pub fn test_write(on: bool) -> usize {
    write_all(on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_sets_the_mute_light_and_nothing_else() {
        let r = report(48, true).unwrap();
        assert_eq!((r[0], r[1], r[2], r[9]), (0x02, 0x00, 0x01, 0x01));
        assert!(r.iter().enumerate().all(|(i, b)| [0, 2, 9].contains(&i) || *b == 0));
        assert_eq!(report(64, false).unwrap()[9], 0);
        assert!(report(547, true).is_none(), "Bluetooth is left alone");
    }

    #[test]
    fn each_press_flips_the_light() {
        ON.store(false, Ordering::Relaxed);
        HELD.store(false, Ordering::Relaxed);
        pressed(true);
        assert!(on());
        // Holding it doesn't flip it again; letting go changes nothing.
        pressed(true);
        pressed(false);
        assert!(on());
        pressed(true);
        assert!(!on());
        pressed(false);
    }
}
