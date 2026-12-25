//! What the first controller is doing right now, and how it has been used: what it sends, what
//! games receive after Padloom's rebinds, how often it reports, and counts of presses and time
//! played. The engine feeds it every tick; the Test page, the stream overlay and the usage counts
//! read it. Everything stays on this PC.

use crate::mapping::PadSnapshot;
use crate::model::Btn;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The moment's state.
#[derive(Clone, Default)]
pub struct Live {
    /// What the controller itself reports. None with no controller connected.
    pub real: Option<PadSnapshot>,
    /// What the virtual controller shows games. None with the virtual controller off.
    pub sent: Option<PadSnapshot>,
    /// Keys and mouse buttons Padloom is holding down for a rebind, macro or script.
    pub keys: BTreeSet<u16>,
    /// How many times a second the controller's state changed, over the last second it moved.
    pub rate: f32,
    /// How many times a second Padloom read it, over the last second.
    pub reads: f32,
    /// "Xbox", "DualSense" and so on.
    pub kind: &'static str,
}

struct State {
    live: Live,
    window: Instant,
    changes: u32,
    ticks: u32,
    usage: Usage,
    loaded: bool,
    saved: Instant,
    dirty: bool,
    counted: Instant,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    f(g.get_or_insert_with(|| State { live: Live::default(), window: now, changes: 0, ticks: 0, usage: Usage::default(), loaded: false, saved: now, dirty: false, counted: now }))
}

/// Presses and time, counted since `since`.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Usage {
    /// The day counting began, as 2026-12-23.
    pub since: String,
    /// Presses of each button, by its name in `Btn`.
    pub buttons: BTreeMap<String, u64>,
    /// Seconds with a controller connected while each game was in front.
    pub games: BTreeMap<String, u64>,
    /// Seconds with a controller connected and in use, per day.
    pub days: BTreeMap<String, u64>,
    /// Every press counted.
    pub presses: u64,
}

impl Usage {
    /// Counts one tick: `was` and `now` are the controller before and after, `secs` the time
    /// between them, `game` the game in front if any, `day` today's date.
    pub fn count(&mut self, was: &PadSnapshot, now: &PadSnapshot, secs: f64, game: Option<&str>, day: &str, whole: &mut f64) {
        if self.since.is_empty() {
            self.since = day.to_string();
        }
        for b in Btn::ALL {
            if now.buttons[b.index()] && !was.buttons[b.index()] {
                *self.buttons.entry(format!("{b:?}")).or_insert(0) += 1;
                self.presses += 1;
            }
        }
        for (i, name) in ["LeftTrigger", "RightTrigger"].iter().enumerate() {
            if now.triggers[i] > 0.5 && was.triggers[i] <= 0.5 {
                *self.buttons.entry((*name).into()).or_insert(0) += 1;
                self.presses += 1;
            }
        }
        // Whole seconds are counted; the rest waits in `whole` for the next tick.
        *whole += secs;
        let add = whole.floor();
        if add >= 1.0 {
            *whole -= add;
            *self.days.entry(day.to_string()).or_insert(0) += add as u64;
            if let Some(g) = game {
                *self.games.entry(g.to_string()).or_insert(0) += add as u64;
            }
        }
        // A year of days is plenty.
        while self.days.len() > 366 {
            let first = self.days.keys().next().cloned().unwrap_or_default();
            self.days.remove(&first);
        }
    }
}

fn usage_path() -> std::path::PathBuf {
    crate::storage::root().join("usage.json")
}

/// A day as 2026-12-23, from seconds since 1970 (UTC).
pub fn day_of(secs: u64) -> String {
    // Howard Hinnant's days-to-civil.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn today() -> String {
    day_of(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// Called by the engine every tick with the first controller's state, what the virtual controller
/// shows for it, the game in front, and whether usage is being counted.
pub fn feed(real: Option<PadSnapshot>, sent: Option<PadSnapshot>, kind: &'static str, game: Option<&str>, count: bool) {
    thread_local! {
        static WHOLE: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    }
    with(|s| {
        let now = Instant::now();
        s.ticks += 1;
        if let (Some(was), Some(new)) = (&s.live.real, &real) {
            let changed = was.buttons != new.buttons || was.triggers != new.triggers || was.sticks != new.sticks;
            if changed {
                s.changes += 1;
            }
            if count {
                if !s.loaded {
                    s.loaded = true;
                    s.usage = std::fs::read_to_string(usage_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                }
                let secs = now.duration_since(s.counted).as_secs_f64().min(1.0);
                let mut whole = WHOLE.get();
                let before = s.usage.presses + s.usage.days.values().sum::<u64>();
                s.usage.count(was, new, secs, game, &today(), &mut whole);
                WHOLE.set(whole);
                s.dirty |= s.usage.presses + s.usage.days.values().sum::<u64>() != before;
            }
        }
        s.counted = now;
        if now.duration_since(s.window) >= Duration::from_secs(1) {
            // A resting controller changes nothing, so the last rate it showed while moving stays.
            if s.changes >= 20 {
                s.live.rate = s.changes as f32 / now.duration_since(s.window).as_secs_f32();
            }
            s.live.reads = s.ticks as f32 / now.duration_since(s.window).as_secs_f32();
            (s.changes, s.ticks) = (0, 0);
            s.window = now;
        }
        if real.is_none() {
            s.live.rate = 0.0;
        }
        s.live.real = real;
        s.live.sent = sent;
        s.live.kind = kind;
        if s.dirty && now.duration_since(s.saved) >= Duration::from_secs(60) {
            s.saved = now;
            s.dirty = false;
            if let Ok(text) = serde_json::to_string(&s.usage) {
                let _ = std::fs::write(usage_path(), text);
            }
        }
    });
}

/// A key or mouse button Padloom pressed or let go of.
pub fn key(vk: u16, down: bool) {
    with(|s| {
        if down {
            s.live.keys.insert(vk);
        } else {
            s.live.keys.remove(&vk);
        }
    });
}

pub fn live() -> Live {
    with(|s| s.live.clone())
}

/// The counts so far: what has been counted this run, or what was saved before.
pub fn usage() -> Usage {
    with(|s| {
        if !s.loaded {
            s.loaded = true;
            s.usage = std::fs::read_to_string(usage_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        }
        s.usage.clone()
    })
}

/// Forgets every count.
pub fn clear_usage() {
    with(|s| {
        s.usage = Usage::default();
        s.loaded = true;
        s.dirty = false;
    });
    let _ = std::fs::remove_file(usage_path());
}

/// How far a stick sits from its centre, 0 to about 1.
pub fn offset(stick: [f32; 2]) -> f32 {
    (stick[0] * stick[0] + stick[1] * stick[1]).sqrt()
}

/// The dead zone, in percent, that hides a stick resting this far from its centre: a little more
/// than the rest itself, in steps of one percent, and never less than 3.
pub fn dead_zone_for(rest: f32) -> u32 {
    ((rest * 100.0 * 1.25).ceil() as u32 + 1).clamp(3, 40)
}

/// What a resting offset says about the stick.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wear {
    Good,
    Slight,
    Drifting,
}

pub fn wear(rest: f32) -> Wear {
    if rest < 0.04 {
        Wear::Good
    } else if rest < 0.10 {
        Wear::Slight
    } else {
        Wear::Drifting
    }
}

/// How round a stick's full circle is: the mean of the furthest it reached in each of `reach`'s
/// directions, and how far the weakest direction falls short of 1. None until every direction
/// has been visited.
pub fn roundness(reach: &[f32]) -> Option<(f32, f32)> {
    if reach.is_empty() || reach.iter().any(|r| *r < 0.3) {
        return None;
    }
    let mean = reach.iter().sum::<f32>() / reach.len() as f32;
    let weakest = reach.iter().copied().fold(f32::MAX, f32::min);
    Some((mean, (1.0 - weakest).max(0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_named_from_the_clock() {
        assert_eq!(day_of(0), "1970-01-01");
        assert_eq!(day_of(951_782_400), "2000-02-29");
        assert_eq!(day_of(1_798_070_400), "2026-12-24");
    }

    #[test]
    fn presses_and_time_are_counted() {
        let mut u = Usage::default();
        let (mut was, mut now) = (PadSnapshot::default(), PadSnapshot::default());
        let mut whole = 0.0;
        now.buttons[Btn::A.index()] = true;
        now.triggers[1] = 0.9;
        u.count(&was, &now, 0.6, Some("Rocket League"), "2026-12-23", &mut whole);
        // Still held: one press, not two.
        was = now;
        u.count(&was, &now, 0.6, Some("Rocket League"), "2026-12-23", &mut whole);
        assert_eq!(u.buttons.get("A"), Some(&1));
        assert_eq!(u.buttons.get("RightTrigger"), Some(&1));
        assert_eq!(u.presses, 2);
        assert_eq!(u.days.get("2026-12-23"), Some(&1));
        assert_eq!(u.games.get("Rocket League"), Some(&1));
        assert_eq!(u.since, "2026-12-23");
        assert!((whole - 0.2).abs() < 1e-9);
    }

    #[test]
    fn a_resting_stick_is_judged_and_given_a_dead_zone() {
        assert_eq!(wear(0.01), Wear::Good);
        assert_eq!(wear(0.07), Wear::Slight);
        assert_eq!(wear(0.2), Wear::Drifting);
        assert_eq!(dead_zone_for(0.0), 3);
        assert_eq!(dead_zone_for(0.08), 11);
        assert_eq!(dead_zone_for(0.9), 40);
    }

    #[test]
    fn a_circle_is_measured_once_it_is_whole() {
        assert_eq!(roundness(&[1.0, 1.0, 0.0, 1.0]), None);
        let (mean, short) = roundness(&[1.0, 0.9, 1.0, 0.9]).unwrap();
        assert!((mean - 0.95).abs() < 1e-6 && (short - 0.1).abs() < 1e-6);
    }
}
