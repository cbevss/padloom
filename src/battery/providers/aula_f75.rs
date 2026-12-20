// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/AulaF75Provider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// The wireless receiver protocol is documented by sanshoku (MIT,
// https://github.com/ushineko/sanshoku/tree/main/aula).

//! The AULA F75 keyboard. Its wireless receiver takes report 0x13 with the read-only battery
//! command 0x4A and a wrapping sum in the last byte. No lighting or configuration command is
//! ever sent.

use crate::battery::hid::{self, Collection};
use crate::battery::{Entry, Kind, Origin, Reading, Standalone, Status};
use std::time::Duration;

pub(super) const WIRELESS_VID: u16 = 0x3554;
/// Compx answers for the rest of vendor 3554, so it needs to know which ID is taken here.
pub(super) const WIRELESS_PID: u16 = 0xFA09;
const WIRED_VID: u16 = 0x258A;
const WIRED_PID: u16 = 0x010C;
const REPORT_ID: u8 = 0x13;
const BATTERY_COMMAND: u8 = 0x4A;
const REPORT_LEN: usize = 20;
const ASK_TIMEOUT: Duration = Duration::from_millis(800);

fn is_wireless(c: &Collection) -> bool {
    (c.vid, c.pid) == (WIRELESS_VID, WIRELESS_PID)
}

fn is_wired(c: &Collection) -> bool {
    (c.vid, c.pid) == (WIRED_VID, WIRED_PID)
}

pub(crate) fn build_request() -> Vec<u8> {
    let mut report = vec![0u8; REPORT_LEN];
    report[0] = REPORT_ID;
    report[1] = BATTERY_COMMAND;
    report[REPORT_LEN - 1] = checksum(&report);
    report
}

/// The sum of every byte but the last, wrapping.
pub(crate) fn checksum(report: &[u8]) -> u8 {
    if report.len() < REPORT_LEN {
        return 0;
    }
    report[..REPORT_LEN - 1].iter().fold(0u8, |sum, b| sum.wrapping_add(*b))
}

pub(crate) fn is_battery_reply(report: &[u8]) -> bool {
    report.len() >= REPORT_LEN && report[0] == REPORT_ID && (report[1] & 0x7F) == BATTERY_COMMAND && report[REPORT_LEN - 1] == checksum(report)
}

pub(crate) fn decode(report: &[u8]) -> Reading {
    if !is_battery_reply(report) {
        return Reading::no_data("invalid AULA reply");
    }
    match (report[6], report[5]) {
        (0x10, _) => Reading::charging().detail("cable connected; the device reports an unreliable 100% while wired"),
        (0x01, level @ 1..=100) => Reading::percentage(level as i32),
        (0x01, _) => Reading::no_data("battery level is out of range"),
        _ => Reading::no_data("unknown power state"),
    }
}

fn read_wireless(collections: &[&Collection]) -> Reading {
    let Some(target) = collections.iter().copied().find(|c| c.usage_page == 0xFF02 && c.input_len == REPORT_LEN && c.output_len == REPORT_LEN) else {
        return Reading::no_data("couldn't find this revision's 0xFF02 battery channel");
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return Reading::no_data("the battery channel didn't open");
    };
    match session.ask(target, &build_request(), &|r: &[u8]| is_battery_reply(r), ASK_TIMEOUT) {
        Some(reply) => decode(&reply),
        None => Reading::no_data("the receiver didn't answer; the request may not be permitted or the keyboard may be asleep"),
    }
}

struct AulaF75;

pub fn provider() -> Box<dyn Standalone> {
    Box::new(AulaF75)
}

impl Standalone for AulaF75 {
    fn name(&self) -> &'static str {
        "AULA F75"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        (vid, pid) == (WIRELESS_VID, WIRELESS_PID) || (vid, pid) == (WIRED_VID, WIRED_PID)
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        let claimed: Vec<&Collection> = all.iter().filter(|c| is_wireless(c) || is_wired(c)).collect();
        if claimed.is_empty() {
            return Vec::new();
        }
        let wireless: Vec<&Collection> = claimed.iter().copied().filter(|c| is_wireless(c)).collect();
        let wired_present = claimed.iter().any(|c| is_wired(c));
        let (reading, origin) = if !wireless.is_empty() {
            let mut reading = read_wireless(&wireless);
            // The receiver is still asked while USB-C powers the board. If the question was
            // allowed but gave no percentage, the cable is still a true thing to show. Before
            // permission it stays "no data", so the page can offer to allow the brand.
            let waiting = hid::waiting_consent().iter().any(|(vid, _)| *vid == WIRELESS_VID);
            if wired_present && reading.status == Status::NoData && !waiting {
                reading = Reading::charging().detail("wired; the receiver did not report a trustworthy percentage");
            }
            let origin = if wired_present && reading.status == Status::Charging { Origin::Cable } else { Origin::Dongle };
            (reading, origin)
        } else {
            // 258A:010C confirms outside power, but the wired interface gives no percentage that
            // can be trusted. The cable is shown as it is: no configuration report is probed and
            // no value is invented.
            (Reading::charging().detail("wired; this interface does not report a trustworthy percentage"), Origin::Cable)
        };
        let mut hardware: Vec<String> = Vec::new();
        for c in &claimed {
            if !hardware.contains(&c.hardware_id()) {
                hardware.push(c.hardware_id());
            }
        }
        let mut e = Entry::new("aula:f75", "AULA F75", reading);
        e.hardware_id = hardware.join(", ");
        e.provider = "AULA F75";
        e.kind = Kind::Keyboard;
        e.origin = origin;
        vec![e]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BATTERY: [u8; 20] = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x61, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xC2];
    const ON_CABLE: [u8; 20] = [0x13, 0x4A, 0x01, 0x00, 0x02, 0x64, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xD4];

    fn with_level(level: u8, state: u8) -> Vec<u8> {
        let mut r = BATTERY.to_vec();
        r[5] = level;
        r[6] = state;
        r[19] = checksum(&r);
        r
    }

    #[test]
    fn the_only_question_is_the_battery_getter() {
        let request = build_request();
        assert_eq!(request.len(), 20);
        assert_eq!((request[0], request[1], request[19]), (0x13, 0x4A, 0x5D));
        assert!(request[2..19].iter().all(|b| *b == 0));
    }

    #[test]
    fn a_valid_reply_gives_the_percentage() {
        assert!(is_battery_reply(&BATTERY));
        assert_eq!(decode(&BATTERY).percent, Some(97));
        assert_eq!(decode(&with_level(1, 0x01)).percent, Some(1));
        assert_eq!(decode(&with_level(100, 0x01)).percent, Some(100));
    }

    #[test]
    fn on_the_cable_the_100_percent_it_reports_is_not_shown() {
        let r = decode(&ON_CABLE);
        assert_eq!((r.status, r.percent), (Status::Charging, None));
    }

    #[test]
    fn a_bad_checksum_or_a_strange_reply_is_no_data() {
        let mut bad = BATTERY;
        bad[5] = 96;
        assert!(!is_battery_reply(&bad));
        assert_eq!((decode(&bad).status, decode(&bad).percent), (Status::NoData, None));
        assert!(!is_battery_reply(&BATTERY[..19]) && !is_battery_reply(&[]));
        assert_eq!(checksum(&[0x13, 0x4A]), 0);
        assert_eq!(decode(&[0xFF; 20]).status, Status::NoData);
    }

    #[test]
    fn a_level_out_of_range_is_no_data_never_0_or_100() {
        for level in [0u8, 101, 0xFF] {
            let r = decode(&with_level(level, 0x01));
            assert_eq!((r.status, r.percent), (Status::NoData, None), "{level}");
        }
        // A power state nobody has seen says nothing about the level.
        let r = decode(&with_level(50, 0x02));
        assert_eq!((r.status, r.percent), (Status::NoData, None));
    }

    #[test]
    fn both_ids_belong_to_the_keyboard() {
        let p = AulaF75;
        assert!(p.handles(0x3554, 0xFA09) && p.handles(0x258A, 0x010C));
        assert!(!p.handles(0x3554, 0xF58C) && !p.handles(0x258A, 0x0001));
    }

    #[test]
    fn on_the_cable_alone_it_shows_the_cable_and_no_number() {
        let all = [Collection { path: "aula-wired".into(), vid: 0x258A, pid: 0x010C, product: "Gaming Keyboard".into(), ..Default::default() }];
        let found = provider().discover(&all);
        assert_eq!(found.len(), 1);
        let e = &found[0];
        assert_eq!((e.reading.status, e.reading.percent, e.origin, e.kind), (Status::Charging, None, Origin::Cable, Kind::Keyboard));
        assert_eq!((e.key.as_str(), e.hardware_id.as_str()), ("aula:f75", "258A:010C"));
        assert!(provider().discover(&[]).is_empty());
    }
}
