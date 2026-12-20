// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/HyperXProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
//
// Report formats only (no code copied), as credited upstream:
//   headsets -> HeadsetControl (GPL-3.0), lib/devices/hyperx_*.hpp; Cloud Alpha Wireless
//               confirmed against hid-hyperx
//   Dart     -> hyperx_pulsefire_dart_reverse_engineering (CC0), protocol/index.md

//! HyperX wireless headsets and the Pulsefire Dart mouse (vendors 0951 Kingston and 03F0 HP).
//! One to three questions for each device in a reading, one at a time.
//!
//! The bytes are hidapi's: the first is the report ID. The Dart uses no report ID, so a 00
//! goes in front of the question and comes off the answer.
//!
//! Left out for now, as upstream: Cloud Alpha S and Cloud 3 (wired, no battery) and the other
//! Pulsefire mice, which nobody has documented yet.

use crate::battery::hid::{self, Collection};
use crate::battery::{known, Entry, Kind, Origin, Reading, Standalone, Status};
use std::time::Duration;

const VID_KINGSTON: u16 = 0x0951;
const VID_HP: u16 = 0x03F0;
const ASK_TIMEOUT: Duration = Duration::from_secs(1);

/// Sends one question and returns the answer `is_reply` accepts. Tests put a fake behind it.
trait Ask {
    fn ask(&mut self, request: &[u8], is_reply: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>>;
}

/// Reads one device. `None` is a device that is off or far from its base.
type Reader = fn(&mut dyn Ask) -> Option<Reading>;

struct Spec {
    name: &'static str,
    vid: u16,
    pids: &'static [u16],
    interface: u8,
    /// 0 accepts any usage page.
    usage_page: u16,
    /// 0 accepts any usage.
    usage: u16,
    kind: Kind,
    wired: bool,
    read: Reader,
}

static SPECS: &[Spec] = &[
    Spec { name: "HyperX Cloud II Wireless", vid: VID_HP, pids: &[0x0696, 0x018B], interface: 0, usage_page: 0xFF90, usage: 0x0303, kind: Kind::Headset, wired: false, read: cloud_ii },
    Spec { name: "HyperX Cloud II Wireless", vid: VID_KINGSTON, pids: &[0x1718], interface: 0, usage_page: 0, usage: 0, kind: Kind::Headset, wired: false, read: cloud_ii_kingston },
    Spec { name: "HyperX Cloud Alpha Wireless", vid: VID_HP, pids: &[0x098D], interface: 3, usage_page: 0xFF43, usage: 0x0202, kind: Kind::Headset, wired: false, read: alpha_wireless },
    Spec { name: "HyperX Cloud Alpha 2 Wireless", vid: VID_HP, pids: &[0x08BE], interface: 2, usage_page: 0xFF13, usage: 0xFF00, kind: Kind::Headset, wired: false, read: alpha2_wireless },
    Spec { name: "HyperX Cloud Flight Wireless", vid: VID_KINGSTON, pids: &[0x16C4, 0x1723], interface: 0, usage_page: 0, usage: 0, kind: Kind::Headset, wired: false, read: cloud_flight },
    Spec { name: "HyperX Pulsefire Dart", vid: VID_KINGSTON, pids: &[0x16E1], interface: 2, usage_page: 0xFF00, usage: 0, kind: Kind::Mouse, wired: false, read: dart },
    Spec { name: "HyperX Pulsefire Dart", vid: VID_KINGSTON, pids: &[0x16E2], interface: 1, usage_page: 0xFF13, usage: 0, kind: Kind::Mouse, wired: true, read: dart },
];

fn spec_for(vid: u16, pid: u16) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.vid == vid && s.pids.contains(&pid))
}

pub fn provider() -> Box<dyn Standalone> {
    Box::new(HyperX)
}

struct HyperX;

impl Standalone for HyperX {
    fn name(&self) -> &'static str {
        "HyperX"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        spec_for(vid, pid).is_some()
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        // Devices present, then the models they belong to, both in the order found.
        let mut ids: Vec<(u16, u16, &'static Spec)> = Vec::new();
        for c in all {
            if let Some(spec) = spec_for(c.vid, c.pid) {
                if !ids.iter().any(|(v, p, _)| (*v, *p) == (c.vid, c.pid)) {
                    ids.push((c.vid, c.pid, spec));
                }
            }
        }
        let mut models: Vec<&'static str> = Vec::new();
        for (_, _, spec) in &ids {
            if !models.contains(&spec.name) {
                models.push(spec.name);
            }
        }
        let mut found = Vec::new();
        for model in models {
            // The same device on its cable and on its dongle is one row, the cable first.
            let mut group: Vec<(u16, u16, &'static Spec)> = ids.iter().filter(|(_, _, s)| s.name == model).copied().collect();
            group.sort_by_key(|(_, _, s)| !s.wired);
            let mut last: Option<Entry> = None;
            for (vid, pid, spec) in group {
                let cols: Vec<&Collection> = all.iter().filter(|c| c.vid == vid && c.pid == pid).collect();
                let e = entry(spec, vid, pid, read(spec, &cols));
                let ok = e.reading.status == Status::Ok;
                last = Some(e);
                if ok {
                    break;
                }
            }
            found.extend(last);
        }
        found
    }
}

/// The real thing behind [`Ask`]: every question goes through `hid::Request`.
struct Session<'a> {
    request: hid::Request,
    target: &'a Collection,
    /// A question went unanswered.
    silent: bool,
}

impl Ask for Session<'_> {
    fn ask(&mut self, request: &[u8], is_reply: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let reply = self.request.ask(self.target, request, is_reply, ASK_TIMEOUT);
        if reply.is_none() {
            self.silent = true;
        }
        reply
    }
}

fn read(spec: &Spec, cols: &[&Collection]) -> Reading {
    let mi = format!("&mi_{:02}", spec.interface);
    let target = cols.iter().copied().find(|c| {
        let path = c.path.to_ascii_lowercase();
        hid::can_ask(c)
            && c.output_len > 0
            && c.input_len > 0
            && (spec.usage_page == 0 || c.usage_page == spec.usage_page)
            && (spec.usage == 0 || c.usage == spec.usage)
            && (path.contains(&mi) || (spec.interface == 0 && !path.contains("&mi_")))
    });
    let Some(target) = target else {
        return Reading::no_data("couldn't find this device's battery channel");
    };
    let Some(request) = hid::Request::open(&[target]) else {
        return Reading::no_data("the battery channel didn't open");
    };
    let mut session = Session { request, target, silent: false };
    match (spec.read)(&mut session) {
        Some(reading) => reading,
        None if session.silent => Reading::no_data("didn't answer; turn the device on and refresh"),
        None => Reading::no_data("off or far from the base; turn it on and refresh"),
    }
}

fn entry(spec: &Spec, vid: u16, pid: u16, reading: Reading) -> Entry {
    let hardware_id = known::id(vid, pid);
    let mut e = Entry::new(&format!("hyperx:{hardware_id}"), spec.name, reading);
    e.hardware_id = hardware_id;
    e.provider = "HyperX";
    e.kind = spec.kind;
    e.origin = if spec.wired { Origin::Cable } else { Origin::Dongle };
    e
}

/// A percentage, or no data if it is out of range. Charging is only said next to a real level.
fn pct(percent: i32, charging: bool) -> Reading {
    let r = Reading::percentage(percent);
    if charging && r.status == Status::Ok { r.charge("charging") } else { r }
}

fn too_short() -> Reading {
    Reading::no_data("reply too short")
}

// ---- Readers: each asks its own questions and hands the answers to the pure parsers ----

fn cloud_ii(ask: &mut dyn Ask) -> Option<Reading> {
    fn is(r: &[u8], cmd: u8) -> bool {
        r.len() > 7 && r[0] == 0x06 && r[1] == 0xFF && r[2] == 0xBB && r[3] == cmd
    }
    let level = ask.ask(&[0x06, 0xFF, 0xBB, 0x02], &|r: &[u8]| is(r, 0x02))?;
    let charge = ask.ask(&[0x06, 0xFF, 0xBB, 0x03], &|r: &[u8]| is(r, 0x03));
    Some(parse_cloud_ii(&level, charge.as_deref()))
}

/// Level in byte 7 of the first answer, charging in byte 4 of the second.
fn parse_cloud_ii(level: &[u8], charge: Option<&[u8]>) -> Reading {
    let Some(&percent) = level.get(7) else { return too_short() };
    pct(percent as i32, charge.and_then(|c| c.get(4)) == Some(&1))
}

fn kingston_request(cmd: u8) -> [u8; 17] {
    [0x06, 0x00, 0x02, 0x00, 0x9A, 0x00, 0x00, 0x68, 0x4A, 0x8E, 0x0A, 0x00, 0x00, 0x00, 0xBB, cmd, 0x00]
}

fn cloud_ii_kingston(ask: &mut dyn Ask) -> Option<Reading> {
    fn is(r: &[u8], cmd: u8) -> bool {
        r.len() > 7 && r[0] == 0x0B && r[2] == 0xBB && r[3] == cmd
    }
    let level = ask.ask(&kingston_request(0x02), &|r: &[u8]| is(r, 0x02))?;
    let charge = ask.ask(&kingston_request(0x03), &|r: &[u8]| is(r, 0x03));
    Some(parse_cloud_ii(&level, charge.as_deref()))
}

/// The dongle also sends 0x21 events on its own, while an answer echoes the command, so an
/// answer is only taken if it carries the command that was asked.
fn alpha_wireless(ask: &mut dyn Ask) -> Option<Reading> {
    fn is(r: &[u8], cmd: u8) -> bool {
        r.len() > 3 && r[0] == 0x21 && r[1] == 0xBB && r[2] == cmd
    }
    let connected = ask.ask(&[0x21, 0xBB, 0x03], &|r: &[u8]| is(r, 0x03))?;
    if connected.get(3) != Some(&0x02) {
        return None;
    }
    let charge = ask.ask(&[0x21, 0xBB, 0x0C], &|r: &[u8]| is(r, 0x0C));
    let level = ask.ask(&[0x21, 0xBB, 0x0B], &|r: &[u8]| is(r, 0x0B))?;
    let Some(&percent) = level.get(3) else { return Some(too_short()) };
    Some(pct(percent as i32, charge.as_deref().and_then(|c| c.get(3)) == Some(&0x01)))
}

fn alpha2_wireless(ask: &mut dyn Ask) -> Option<Reading> {
    let connected = ask.ask(&[0x52, 0x01], &|r: &[u8]| r.len() > 2 && r[0] == 0x53 && r[1] == 0x01)?;
    if connected.get(2).is_none_or(|b| *b == 0x00) {
        return None;
    }
    let battery = ask.ask(&[0x50, 0x02], &|r: &[u8]| r.len() > 3 && r[0] == 0x51 && r[1] == 0x02)?;
    Some(parse_alpha2(&battery))
}

/// Level in byte 2, charging in byte 3.
fn parse_alpha2(r: &[u8]) -> Reading {
    let (Some(&percent), Some(&charge)) = (r.get(2), r.get(3)) else { return too_short() };
    pct(percent as i32, charge == 0x01)
}

fn cloud_flight(ask: &mut dyn Ask) -> Option<Reading> {
    let r = ask.ask(&[0x21, 0xFF, 0x05], &|r: &[u8]| r.len() > 4)?;
    Some(parse_flight(&r))
}

/// Voltage in bytes 3 and 4. Above 4107 mV the headset is on its charger and gives no level.
fn parse_flight(r: &[u8]) -> Reading {
    let (Some(&hi), Some(&lo)) = (r.get(3), r.get(4)) else { return too_short() };
    let mv = (hi as i32) << 8 | lo as i32;
    if mv > 0x100B {
        return Reading::charging().detail("charging; the headset doesn't report its level on the charger");
    }
    Reading::percentage(flight_percent(mv)).detail("estimated from voltage")
}

/// Sampled from HeadsetControl's estimate for the Flight. If testers see odd values, this is
/// the table to calibrate.
const FLIGHT_CURVE: &[(i32, i32)] = &[
    (3975, 100),
    (3950, 93),
    (3925, 87),
    (3900, 82),
    (3875, 77),
    (3850, 71),
    (3825, 64),
    (3800, 55),
    (3775, 46),
    (3750, 36),
    (3725, 26),
    (3700, 16),
    (3675, 9),
    (3650, 5),
    (3500, 0),
];

fn flight_percent(mv: i32) -> i32 {
    if mv >= FLIGHT_CURVE[0].0 {
        return 100;
    }
    for pair in FLIGHT_CURVE.windows(2) {
        let ((hi_mv, hi_pct), (lo_mv, lo_pct)) = (pair[0], pair[1]);
        if mv >= lo_mv {
            // Halves round to even, as upstream's Math.Round does.
            return (lo_pct as f64 + (mv - lo_mv) as f64 * (hi_pct - lo_pct) as f64 / (hi_mv - lo_mv) as f64).round_ties_even() as i32;
        }
    }
    0
}

/// The Dart: question 51 (no report ID, hence the 00 in front); the answer is 51, three
/// bytes, then level and charging.
fn dart(ask: &mut dyn Ask) -> Option<Reading> {
    let r = ask.ask(&[0x00, 0x51], &|r: &[u8]| r.len() > 6 && r[0] == 0x00 && r[1] == 0x51)?;
    Some(parse_dart(&r[1..]))
}

/// The answer without its leading 00: level in byte 4, charging in byte 5.
fn parse_dart(d: &[u8]) -> Reading {
    let (Some(&percent), Some(&charge)) = (d.get(4), d.get(5)) else { return too_short() };
    pct(percent as i32, charge == 0x01)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers like the Alpha Wireless dongle, with noise before the real answer.
    struct FakeAlpha {
        percent: u8,
        connected: u8,
        asked: usize,
    }

    impl Ask for FakeAlpha {
        fn ask(&mut self, request: &[u8], is_reply: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
            self.asked += 1;
            let command = request[2];
            let value = match command {
                0x03 => self.connected,
                0x0C => 0x01,
                _ => self.percent,
            };
            let reports = [
                vec![0x21, 0xBB, command],       // too short
                vec![0x21, 0x00, command, 0x01], // wrong signature
                vec![0x21, 0xBB, 0x24, 0x01],    // an event the dongle sends on its own
                vec![0x21, 0xBB, command, value],
            ];
            reports.iter().find(|r| is_reply(r)).cloned()
        }
    }

    /// A device that never answers.
    struct Silent(usize);

    impl Ask for Silent {
        fn ask(&mut self, _request: &[u8], _is_reply: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
            self.0 += 1;
            None
        }
    }

    #[test]
    fn cloud_ii_gives_its_level_and_charging() {
        let level: [u8; 8] = [0x06, 0xFF, 0xBB, 0x02, 0, 0, 0, 66];
        let not_charging: &[u8] = &[0x06, 0xFF, 0xBB, 0x03, 0x00];
        let is_charging: &[u8] = &[0x06, 0xFF, 0xBB, 0x03, 0x01];
        let idle = parse_cloud_ii(&level, Some(not_charging));
        assert_eq!((idle.percent, idle.charge_text), (Some(66), None));
        let charging = parse_cloud_ii(&level, Some(is_charging));
        assert_eq!(charging.charge_text.as_deref(), Some("charging"));
        // No answer about charging still leaves the level.
        assert_eq!(parse_cloud_ii(&level, None).percent, Some(66));
        // The Kingston dongle is asked with BB and the command near the end.
        assert_eq!((kingston_request(0x02)[14], kingston_request(0x02)[15]), (0xBB, 0x02));
        assert_eq!(kingston_request(0x03)[15], 0x03);
    }

    #[test]
    fn cloud_alpha_takes_only_the_answer_to_what_it_asked() {
        let mut fake = FakeAlpha { percent: 73, connected: 0x02, asked: 0 };
        let r = alpha_wireless(&mut fake).unwrap();
        assert_eq!((r.percent, r.charge_text.as_deref(), fake.asked), (Some(73), Some("charging"), 3));
        // Out of range is no data, and says nothing about charging.
        let r = alpha_wireless(&mut FakeAlpha { percent: 150, connected: 0x02, asked: 0 }).unwrap();
        assert_eq!((r.status, r.percent, r.charge_text), (Status::NoData, None, None));
        // A headset that isn't connected is asked nothing more.
        let mut off = FakeAlpha { percent: 73, connected: 0x01, asked: 0 };
        assert!(alpha_wireless(&mut off).is_none() && off.asked == 1);
    }

    #[test]
    fn a_device_that_stays_silent_gives_nothing_after_one_question() {
        for read in [cloud_ii as Reader, cloud_ii_kingston, alpha_wireless, alpha2_wireless, cloud_flight, dart] {
            let mut silent = Silent(0);
            assert!(read(&mut silent).is_none());
            assert_eq!(silent.0, 1);
        }
    }

    #[test]
    fn cloud_alpha_2_and_the_dart_give_a_percentage() {
        assert_eq!(parse_alpha2(&[0x51, 0x02, 73, 0x00]).percent, Some(73));
        assert_eq!(parse_alpha2(&[0x51, 0x02, 73, 0x01]).charge_text.as_deref(), Some("charging"));
        assert_eq!(parse_dart(&[0x51, 0, 0, 0x03, 57, 0x00]).percent, Some(57));
        assert_eq!(parse_dart(&[0x51, 0, 0, 0x03, 57, 0x01]).charge_text.as_deref(), Some("charging"));
    }

    #[test]
    fn cloud_flight_estimates_from_voltage() {
        // 3800 mV.
        let r = parse_flight(&[0x21, 0xFF, 0x05, 0x0E, 0xD8]);
        assert_eq!((r.status, r.percent), (Status::Ok, Some(55)));
        // Above 4107 mV it is on the charger and has no level.
        let r = parse_flight(&[0x21, 0xFF, 0x05, 0x10, 0x20]);
        assert_eq!((r.status, r.percent), (Status::Charging, None));
        assert_eq!((flight_percent(3400), flight_percent(3500), flight_percent(3975), flight_percent(4100)), (0, 0, 100, 100));
        // Between two points of the curve.
        assert_eq!(flight_percent(3810), 59);
        // The estimate never leaves 0 to 100.
        assert!((0..=0x100B).all(|mv| (0..=100).contains(&flight_percent(mv))));
    }

    #[test]
    fn garbage_is_no_data_never_a_number() {
        let is_charging: &[u8] = &[0x06, 0xFF, 0xBB, 0x03, 0x01];
        for r in [
            parse_alpha2(&[0x51, 0x02, 150, 0x01]),
            parse_dart(&[0x51, 0, 0, 0x03, 101, 0x01]),
            parse_cloud_ii(&[0x06, 0xFF, 0xBB, 0x02, 0, 0, 0, 255], Some(is_charging)),
            // Too short.
            parse_cloud_ii(&[0x06, 0xFF, 0xBB, 0x02], None),
            parse_alpha2(&[0x51, 0x02, 73]),
            parse_dart(&[0x51, 0, 0, 0x03, 57]),
            parse_flight(&[0x21, 0xFF, 0x05, 0x0E]),
            parse_flight(&[]),
        ] {
            assert_eq!((r.status, r.percent, r.charge_text), (Status::NoData, None, None));
        }
    }

    #[test]
    fn devices_are_told_apart_by_vendor_and_product() {
        let p = provider();
        assert!(p.handles(0x03F0, 0x0696) && p.handles(0x0951, 0x16E2));
        // The same product ID under the other vendor, and a wired keyboard, are not ours.
        assert!(!p.handles(0x0951, 0x0696) && !p.handles(0x0951, 0x16B7));
        assert!(provider().discover(&[]).is_empty());
    }
}
