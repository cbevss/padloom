//! Records keyboard and mouse-button presses with timing and turns them into macro steps.
//! Polls key state on its own thread so recording works while another app has focus.

use crate::model::MacroStep;
use crate::platform;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyEvent {
    pub ms: u64,
    pub vk: u16,
    pub down: bool,
}

pub struct Recorder {
    stop: Arc<AtomicBool>,
    events: Arc<Mutex<Vec<KeyEvent>>>,
    handle: Option<std::thread::JoinHandle<()>>,
    pub started: Instant,
}

const MAX_EVENTS: usize = 4000;

impl Recorder {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let events = Arc::new(Mutex::new(Vec::new()));
        let started = Instant::now();
        let (s, e) = (stop.clone(), events.clone());
        let handle = std::thread::Builder::new()
            .name("padloom-recorder".into())
            .spawn(move || {
                // Keys already held when recording starts (e.g. the mouse click on Record) are ignored until released.
                let mut prev: Vec<u16> = platform::keys_down();
                let mut ignore: Vec<u16> = prev.clone();
                while !s.load(Ordering::Relaxed) {
                    let now = platform::keys_down();
                    let ms = started.elapsed().as_millis() as u64;
                    let mut log = e.lock().unwrap_or_else(|p| p.into_inner());
                    for vk in now.iter().filter(|v| !prev.contains(v)) {
                        ignore.retain(|x| x != vk);
                        if log.len() < MAX_EVENTS {
                            log.push(KeyEvent { ms, vk: *vk, down: true });
                        }
                    }
                    for vk in prev.iter().filter(|v| !now.contains(v)) {
                        if ignore.contains(vk) {
                            ignore.retain(|x| x != vk);
                        } else if log.len() < MAX_EVENTS {
                            log.push(KeyEvent { ms, vk: *vk, down: false });
                        }
                    }
                    drop(log);
                    prev = now;
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
            .ok();
        Self { stop, events, handle, started }
    }

    pub fn event_count(&self) -> usize {
        self.events.lock().map(|e| e.len()).unwrap_or(0)
    }

    /// Stops and returns the recording as steps. The trailing left click (pressing Stop) is dropped.
    pub fn finish(mut self) -> Vec<MacroStep> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let mut ev = std::mem::take(&mut *self.events.lock().unwrap_or_else(|p| p.into_inner()));
        trim_stop_click(&mut ev);
        to_steps(&ev)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Drops the final left-button press (and its release, if captured) that clicked Stop.
pub fn trim_stop_click(ev: &mut Vec<KeyEvent>) {
    if let Some(pos) = ev.iter().rposition(|e| e.vk == 0x01 && e.down) {
        if ev[pos + 1..].iter().all(|e| e.vk == 0x01 && !e.down) {
            ev.truncate(pos);
        }
    }
}

/// Converts raw events to Down/Up steps with the recorded gaps as waits. Keys still held at the end are released.
pub fn to_steps(ev: &[KeyEvent]) -> Vec<MacroStep> {
    let mut steps = Vec::new();
    let mut held: Vec<u16> = Vec::new();
    let mut last_ms: Option<u64> = None;
    for e in ev {
        if !e.down && !held.contains(&e.vk) {
            continue;
        }
        if let Some(l) = last_ms {
            let gap = e.ms.saturating_sub(l);
            if gap >= 5 {
                steps.push(MacroStep::Wait { ms: gap.min(60_000) as u32 });
            }
        }
        last_ms = Some(e.ms);
        if e.down {
            held.push(e.vk);
            steps.push(MacroStep::Down { vk: e.vk });
        } else {
            held.retain(|v| *v != e.vk);
            steps.push(MacroStep::Up { vk: e.vk });
        }
    }
    for vk in held.into_iter().rev() {
        steps.push(MacroStep::Up { vk });
    }
    steps
}

/// Turns quick press/release pairs into taps and removes waits shorter than `min_wait` ms.
pub fn simplify(steps: &[MacroStep], min_wait: u32) -> Vec<MacroStep> {
    let mut out: Vec<MacroStep> = Vec::new();
    let mut i = 0;
    while i < steps.len() {
        match (&steps[i], steps.get(i + 1), steps.get(i + 2)) {
            (MacroStep::Down { vk }, Some(MacroStep::Up { vk: u }), _) if vk == u => {
                out.push(MacroStep::Tap { vk: *vk });
                i += 2;
            }
            (MacroStep::Down { vk }, Some(MacroStep::Wait { ms }), Some(MacroStep::Up { vk: u })) if vk == u && *ms <= 150 => {
                out.push(MacroStep::Tap { vk: *vk });
                i += 3;
            }
            (MacroStep::Wait { ms }, _, _) if *ms < min_wait => i += 1,
            (s, _, _) => {
                out.push(s.clone());
                i += 1;
            }
        }
    }
    // Merge consecutive waits left behind by removals.
    let mut merged: Vec<MacroStep> = Vec::new();
    for s in out {
        if let (Some(MacroStep::Wait { ms: a }), MacroStep::Wait { ms: b }) = (merged.last_mut(), &s) {
            *a = (*a + *b).min(60_000);
            continue;
        }
        merged.push(s);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ms: u64, vk: u16, down: bool) -> KeyEvent {
        KeyEvent { ms, vk, down }
    }

    #[test]
    fn records_with_gaps_and_drops_stop_click() {
        let mut e = vec![ev(100, 0x41, true), ev(180, 0x41, false), ev(400, 0x42, true), ev(900, 0x01, true), ev(960, 0x01, false)];
        trim_stop_click(&mut e);
        let s = to_steps(&e);
        assert_eq!(
            s,
            vec![
                MacroStep::Down { vk: 0x41 },
                MacroStep::Wait { ms: 80 },
                MacroStep::Up { vk: 0x41 },
                MacroStep::Wait { ms: 220 },
                MacroStep::Down { vk: 0x42 },
                MacroStep::Up { vk: 0x42 },
            ]
        );
    }

    #[test]
    fn simplify_makes_taps() {
        let s = vec![
            MacroStep::Down { vk: 0x41 },
            MacroStep::Wait { ms: 80 },
            MacroStep::Up { vk: 0x41 },
            MacroStep::Wait { ms: 10 },
            MacroStep::Wait { ms: 300 },
            MacroStep::Down { vk: 0x10 },
            MacroStep::Wait { ms: 400 },
            MacroStep::Up { vk: 0x10 },
        ];
        assert_eq!(
            simplify(&s, 20),
            vec![MacroStep::Tap { vk: 0x41 }, MacroStep::Wait { ms: 300 }, MacroStep::Down { vk: 0x10 }, MacroStep::Wait { ms: 400 }, MacroStep::Up { vk: 0x10 }]
        );
    }
}
