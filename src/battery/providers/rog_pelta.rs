// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/RogPeltaProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! ASUS ROG Pelta headset on its 2.4 GHz receiver (0B05:1B84). The receiver's vendor
//! collection (usage page 0xFF00, 64-byte reports) uses report 0xCC, group 0x12:
//!   - 0x07: the answer to the question carries the level in byte 6;
//!   - 0x08: charging flag in byte 5 (1 = charging). It is the answer to the 0x08 question,
//!     AND the headset sends it on its own when the cable is plugged or unplugged
//!     (captured: 01 / 00 / 01 as the cable went in, out, in);
//!   - 0x09: sent by the headset on its own whenever the level changes
//!     (captured: CC 12 09 00 00 4A / 4B / 4C while charging 74 -> 76%), level in byte 5.
//! An answer echoes bytes 1-2 of the question; FF AA in bytes 1-2 or 5-6 means the headset
//! did not answer (asleep or off).
//!
//! Between readings Padloom only listens for 0x08 and 0x09 (one handle, nothing sent), so the
//! level and charging update live. Each reading asks 0x07 and 0x08 once through
//! `hid::Request`. No lighting or configuration command.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

const VID: u16 = 0x0B05;
const PID: u16 = 0x1B84;
const VENDOR_PAGE: u16 = 0xFF00;
const REPORT_LENGTH: usize = 64;
const REPORT_ID: u8 = 0xCC;
const GROUP: u8 = 0x12;
const BATTERY_COMMAND: u8 = 0x07;
const CHARGE_COMMAND: u8 = 0x08;
const LEVEL_PUSH: u8 = 0x09;
const ASK_TIMEOUT: Duration = Duration::from_millis(1500);

fn is_target(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && c.usage_page == VENDOR_PAGE && c.input_len >= REPORT_LENGTH && c.output_len >= REPORT_LENGTH
}

/// What is known about the one headset. The listener takes plain `fn`s, so what they hear is
/// kept here and not inside the provider.
static STATE: Mutex<PeltaState> = Mutex::new(PeltaState::new());

fn state() -> MutexGuard<'static, PeltaState> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn provider() -> Box<dyn Provider> {
    Box::new(RogPelta { listener: hid::Listener::new("ROG Pelta", is_target, on_report, 1) })
}

struct RogPelta {
    listener: hid::Listener,
}

/// Runs on the listener's thread for every report on the open handle.
fn on_report(r: &[u8]) -> Option<u8> {
    if let Some(charging) = parse_charge_push(r) {
        let changed = state().set_charging(charging);
        if changed {
            crate::battery::log(if charging { "ROG Pelta: charging" } else { "ROG Pelta: off the charger" });
            // The listener only tells of a new level; a change in charging is told here.
            crate::battery::live_changed();
        }
        return None;
    }
    state().observe(parse_push(r))
}

impl Provider for RogPelta {
    fn name(&self) -> &'static str {
        "ROG Pelta"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID)]
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "asus:rog-pelta".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "ROG Pelta".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        if !ctx.is_present(VID, PID) {
            return Reading::disconnected().detail("ROG Pelta receiver not present");
        }
        let Some(target) = ctx.all.iter().find(|c| is_target(c)) else {
            return Reading::no_data("couldn't find the receiver's 0xFF00 channel");
        };
        self.listener.ensure(ctx.all);

        // One question for each reading. During a live update (or without permission, or when
        // only listening) the question isn't sent, and what was heard counts.
        if let Some(mut request) = hid::Request::open(&[target]) {
            let battery = request.ask(target, &build_request(BATTERY_COMMAND), &|r: &[u8]| is_reply_to(r, BATTERY_COMMAND), ASK_TIMEOUT);
            if let Some(level) = battery.and_then(|b| parse_level(&b)) {
                let charge = request.ask(target, &build_request(CHARGE_COMMAND), &|r: &[u8]| is_reply_to(r, CHARGE_COMMAND), ASK_TIMEOUT);
                let charging = charge.map(|c| parse_charging(&c));
                state().reset(level, charging);
                return shown(level, charging, SystemTime::now());
            }
        }

        let known = state().snapshot();
        if let (Some(level), charging, Some(seen)) = known {
            return shown(level, charging, seen);
        }
        Reading::no_data("the receiver didn't answer; the request may not be permitted, the headset may be off, or Armoury Crate may be holding the channel")
    }

    fn listener(&mut self) -> Option<&mut hid::Listener> {
        Some(&mut self.listener)
    }
}

fn shown(level: u8, charging: Option<bool>, seen: SystemTime) -> Reading {
    let r = Reading::percentage(level as i32).seen(seen);
    if charging == Some(true) { r.charge("charging") } else { r }
}

fn build_request(command: u8) -> [u8; 3] {
    [REPORT_ID, GROUP, command]
}

fn is_reply_to(r: &[u8], command: u8) -> bool {
    r.len() >= 7 && r[0] == REPORT_ID && r[1] == GROUP && r[2] == command
}

fn is_error(r: &[u8]) -> bool {
    r.len() >= 7 && ((r[1] == 0xFF && r[2] == 0xAA) || (r[5] == 0xFF && r[6] == 0xAA))
}

/// Level 0-100 from a 0x07 answer; nothing when the answer is wrong, an error, or out of range.
fn parse_level(r: &[u8]) -> Option<u8> {
    (is_reply_to(r, BATTERY_COMMAND) && !is_error(r) && r[6] <= 100).then(|| r[6])
}

fn parse_charging(r: &[u8]) -> bool {
    is_reply_to(r, CHARGE_COMMAND) && !is_error(r) && r[5] == 1
}

/// Charging flag from a 0x08 report (sent on its own on plug and unplug); nothing unless
/// byte 5 is 0 or 1.
fn parse_charge_push(r: &[u8]) -> Option<bool> {
    (is_reply_to(r, CHARGE_COMMAND) && !is_error(r) && r[5] <= 1).then(|| r[5] == 1)
}

/// Level 0-100 from the 0x09 report the headset sends on its own; nothing otherwise.
fn parse_push(r: &[u8]) -> Option<u8> {
    (is_reply_to(r, LEVEL_PUSH) && !is_error(r) && r[5] <= 100).then(|| r[5])
}

/// The last known level and charging state, from questions and from what the headset sends on
/// its own. A 0x08 report sets charging directly. Without one, a level that rises means
/// charging and one that falls means not. Unknown stays unknown.
struct PeltaState {
    level: Option<u8>,
    charging: Option<bool>,
    seen: Option<SystemTime>,
}

impl PeltaState {
    const fn new() -> PeltaState {
        PeltaState { level: None, charging: None, seen: None }
    }

    fn snapshot(&self) -> (Option<u8>, Option<bool>, Option<SystemTime>) {
        (self.level, self.charging, self.seen)
    }

    fn reset(&mut self, level: u8, charging: Option<bool>) {
        self.level = Some(level);
        self.charging = charging;
        self.seen = Some(SystemTime::now());
    }

    /// True when the state changed.
    fn set_charging(&mut self, charging: bool) -> bool {
        let changed = self.charging != Some(charging);
        self.charging = Some(charging);
        if self.level.is_some() {
            self.seen = Some(SystemTime::now());
        }
        changed
    }

    fn observe(&mut self, level: Option<u8>) -> Option<u8> {
        let now = level?;
        if let Some(before) = self.level.filter(|before| *before != now) {
            self.charging = Some(now > before);
        }
        self.level = Some(now);
        self.seen = Some(SystemTime::now());
        Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery_reply(level: u8) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[..3].copy_from_slice(&[0xCC, 0x12, 0x07]);
        r[6] = level;
        r
    }

    #[test]
    fn only_the_two_read_questions_are_asked() {
        assert_eq!(build_request(0x07), [0xCC, 0x12, 0x07]);
        assert_eq!(build_request(0x08), [0xCC, 0x12, 0x08]);
    }

    #[test]
    fn the_level_comes_from_the_answer_to_the_battery_question() {
        assert_eq!(parse_level(&battery_reply(83)), Some(83));
        assert_eq!(parse_level(&battery_reply(0)), Some(0));
        assert_eq!(parse_level(&battery_reply(100)), Some(100));
    }

    #[test]
    fn a_bad_level_answer_is_no_data() {
        // Out of range.
        assert_eq!(parse_level(&battery_reply(101)), None);
        assert_eq!(parse_level(&battery_reply(255)), None);
        // FF AA: the headset didn't answer.
        let mut error = battery_reply(83);
        error[5] = 0xFF;
        error[6] = 0xAA;
        assert_eq!(parse_level(&error), None);
        // The answer to another command.
        let mut other = battery_reply(83);
        other[2] = 0x08;
        assert_eq!(parse_level(&other), None);
        // Too short, and empty.
        assert_eq!(parse_level(&[0xCC, 0x12, 0x07]), None);
        assert_eq!(parse_level(&[]), None);
    }

    #[test]
    fn charging_is_read_from_the_answer_and_from_plug_reports() {
        let mut charge = [0u8; 64];
        charge[..3].copy_from_slice(&[0xCC, 0x12, 0x08]);
        charge[5] = 1;
        assert!(parse_charging(&charge));
        charge[5] = 0;
        assert!(!parse_charging(&charge));
        // What the headset sends on its own when the cable goes in and out.
        assert_eq!(parse_charge_push(&[0xCC, 0x12, 0x08, 0x00, 0x00, 0x01, 0x00]), Some(true));
        assert_eq!(parse_charge_push(&[0xCC, 0x12, 0x08, 0x00, 0x00, 0x00, 0x00]), Some(false));
        // An odd byte, a level report, an error and a short report say nothing.
        assert_eq!(parse_charge_push(&[0xCC, 0x12, 0x08, 0x00, 0x00, 0x07, 0x00]), None);
        assert_eq!(parse_charge_push(&[0xCC, 0x12, 0x09, 0x00, 0x00, 0x01, 0x00]), None);
        assert_eq!(parse_charge_push(&[0xCC, 0x12, 0x08, 0x00, 0x00, 0xFF, 0xAA]), None);
        assert_eq!(parse_charge_push(&[0xCC, 0x12, 0x08]), None);
    }

    #[test]
    fn the_level_the_headset_sends_on_its_own_is_heard() {
        // Captured: CC 12 09 00 00 4A = 74%.
        assert_eq!(parse_push(&[0xCC, 0x12, 0x09, 0x00, 0x00, 0x4A, 0x00]), Some(74));
        assert_eq!(parse_push(&[0xCC, 0x12, 0x09, 0x00, 0x00, 0x65, 0x00]), None);
        assert_eq!(parse_push(&[0xCC, 0x12, 0x09, 0x00, 0x00, 0xFF, 0xAA]), None);
        // The answer to the level question is not a push.
        assert_eq!(parse_push(&battery_reply(83)), None);
        assert_eq!(parse_push(&[]), None);
    }

    #[test]
    fn a_rising_level_means_charging_and_a_falling_one_means_not() {
        let mut trend = PeltaState::new();
        assert_eq!(trend.observe(None), None);
        trend.observe(Some(74));
        assert_eq!(trend.charging, None);
        trend.observe(Some(75));
        assert_eq!(trend.charging, Some(true));
        // The same level keeps the state.
        trend.observe(Some(75));
        assert_eq!(trend.charging, Some(true));
        trend.observe(Some(74));
        assert_eq!(trend.charging, Some(false));
        // What was asked holds until the level moves.
        trend.reset(60, Some(true));
        assert_eq!(trend.charging, Some(true));
        // A plug report changes the state; the same flag again is no change.
        assert!(trend.set_charging(false) && trend.charging == Some(false));
        assert!(!trend.set_charging(false));
        assert!(trend.set_charging(true));
        let (level, charging, seen) = trend.snapshot();
        assert_eq!((level, charging, seen.is_some()), (Some(60), Some(true), true));
    }

    #[test]
    fn a_reading_shows_charging_only_when_it_is_known() {
        let now = SystemTime::now();
        assert_eq!(shown(74, Some(true), now).charge_text.as_deref(), Some("charging"));
        assert_eq!(shown(74, Some(false), now).charge_text, None);
        assert_eq!(shown(74, None, now).charge_text, None);
        assert_eq!((shown(74, None, now).percent, shown(74, None, now).observed), (Some(74), Some(now)));
    }

    #[test]
    fn only_the_pelta_receiver_is_claimed() {
        let mut p = provider();
        assert_eq!(p.ids(), vec![(0x0B05, 0x1B84)]);
        assert_eq!(p.logical_key(0x0B05, 0x1B84), "asus:rog-pelta");
        assert!(p.listener().is_some_and(|l| !l.is_listening()));
        let receiver = Collection { vid: VID, pid: PID, usage_page: 0xFF00, input_len: 64, output_len: 64, ..Default::default() };
        assert!(is_target(&receiver));
        assert!(!is_target(&Collection { usage_page: 0x000C, ..receiver.clone() }));
        assert!(!is_target(&Collection { output_len: 0, ..receiver.clone() }));
        assert!(!is_target(&Collection { pid: 0x1B85, ..receiver }));
    }
}
