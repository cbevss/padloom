// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/AtkMouseProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! The ATK 1K DONGLE-PAW, a Pixart protocol seen in local captures. A nine-byte feature report
//! `00 82 00 ...` asks for the battery. The answer arrives as an input report on FF10/1, with
//! the percentage in byte 9 as Windows hands it over.

use crate::battery::hid::{self, Collection};
use crate::battery::known;
use crate::battery::{Entry, Kind, Origin, Reading, Standalone};
use std::time::Duration;

const VID: u16 = 0x373B;
const PID: u16 = 0x10F0;
const REPORT_LEN: usize = 65;
const REQUEST_LEN: usize = 9;
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) fn is_target(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && c.usage_page == 0xFF10 && c.usage == 1 && c.input_len == REPORT_LEN && c.feature_len == REQUEST_LEN
}

pub(crate) fn battery_request() -> [u8; REQUEST_LEN] {
    let mut request = [0u8; REQUEST_LEN];
    request[1] = 0x82;
    request
}

/// The percentage and whether it is charging, from a status (81) or battery (82) report.
pub(crate) fn parse(report: &[u8]) -> Option<(u8, bool)> {
    if report.len() != REPORT_LEN || report[0] != 0 {
        return None;
    }
    let status = report[1..7] == [0x81, 0x05, 0x01, 0x00, 0x01, 0x01];
    let battery = report[1..7] == [0x82, 0x08, 0x02, 0x00, 0xFF, 0x03];
    if (!status && !battery) || report[7] != 0 || report[8] != 0 || report[10] != 1 {
        return None;
    }
    // The top bit says charging; it never hides a level that makes no sense.
    let percent = report[9] & 0x7F;
    (percent <= 100).then_some((percent, report[9] & 0x80 != 0))
}

/// Only the answer to the question counts as its reply, not a status report passing by.
fn is_battery_reply(r: &[u8]) -> bool {
    parse(r).is_some() && r[1] == 0x82
}

fn read(claimed: &[&Collection]) -> Reading {
    let targets: Vec<&Collection> = claimed.iter().copied().filter(|c| is_target(c)).collect();
    let &[target] = targets.as_slice() else {
        return Reading::no_data("mouse channel FF10/1 could not be identified");
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return Reading::no_data("mouse battery channel unavailable");
    };
    let Some(report) = session.ask_feature(target, &battery_request(), &|r: &[u8]| is_battery_reply(r), REPLY_TIMEOUT) else {
        return Reading::no_data("mouse did not respond or queries are disabled. Wake the mouse and refresh");
    };
    match parse(&report) {
        Some((percent, charging)) => Reading::percentage(percent as i32).charge(if charging { "charging" } else { "" }),
        None => Reading::no_data("mouse did not respond or queries are disabled. Wake the mouse and refresh"),
    }
}

struct AtkMouse;

pub fn provider() -> Box<dyn Standalone> {
    Box::new(AtkMouse)
}

impl Standalone for AtkMouse {
    fn name(&self) -> &'static str {
        "ATK Pixart"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        vid == VID && pid == PID
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        let claimed: Vec<&Collection> = all.iter().filter(|c| c.vid == VID && c.pid == PID).collect();
        if claimed.is_empty() {
            return Vec::new();
        }
        let mut e = Entry::new("atk:1k-paw", "ATK 1K DONGLE-PAW", read(&claimed));
        e.hardware_id = known::id(VID, PID);
        e.provider = "ATK Pixart";
        e.kind = Kind::Mouse;
        e.origin = Origin::Dongle;
        vec![e]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    /// A report as Windows gives it: the report ID 0, then the status or battery answer.
    fn report(capacity: u8, battery: bool) -> Vec<u8> {
        let mut r = vec![0u8; 65];
        let header: [u8; 9] = if battery { [0, 0x82, 8, 2, 0, 0xFF, 3, 0, 0] } else { [0, 0x81, 5, 1, 0, 1, 1, 0, 0] };
        r[..9].copy_from_slice(&header);
        r[9] = capacity;
        r[10] = 1;
        r
    }

    #[test]
    fn byte_9_is_the_percentage_and_its_top_bit_is_charging() {
        assert_eq!(parse(&report(0x1F, false)), Some((31, false)));
        assert_eq!(parse(&report(0x9F, false)), Some((31, true)));
        assert_eq!(parse(&report(0xB3, true)), Some((51, true)));
        assert_eq!(parse(&report(0, false)), Some((0, false)));
        assert_eq!(parse(&report(100, false)), Some((100, false)));
    }

    #[test]
    fn a_level_above_100_is_no_data_even_with_the_charging_bit() {
        assert_eq!(parse(&report(101, false)), None);
        assert_eq!(parse(&report(0xFF, false)), None);
        assert_eq!(parse(&report(0xFF, true)), None);
    }

    #[test]
    fn a_report_of_another_shape_is_ignored() {
        let good = report(0x1F, false);
        // Without the leading report ID, cut short, empty.
        assert_eq!(parse(&good[1..]), None);
        assert_eq!(parse(&good[..10]), None);
        assert_eq!(parse(&[]), None);
        let changed = |at: usize, to: u8| {
            let mut r = good.clone();
            r[at] = to;
            r
        };
        // Another report ID, the two commands mixed up, an unfinished signature.
        assert_eq!(parse(&changed(0, 1)), None);
        assert_eq!(parse(&changed(2, 0x08)), None);
        assert_eq!(parse(&changed(10, 0)), None);
        assert_eq!(parse(&changed(7, 1)), None);
        // A sensor report.
        let mut sensor = good.clone();
        sensor[1] = 0xFA;
        sensor[2] = 0x0F;
        assert_eq!(parse(&sensor), None);
    }

    #[test]
    fn only_the_battery_answer_counts_as_the_reply() {
        assert!(is_battery_reply(&report(0xB3, true)));
        assert!(!is_battery_reply(&report(0x1F, false)));
        assert!(!is_battery_reply(&report(0xFF, true)) && !is_battery_reply(&[]));
    }

    #[test]
    fn the_question_is_the_nine_bytes_seen_in_the_capture() {
        assert_eq!(battery_request(), [0, 0x82, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn only_ff10_usage_1_with_65_byte_reports_is_the_channel() {
        let target = Collection { path: "fake".into(), vid: 0x373B, pid: 0x10F0, usage_page: 0xFF10, usage: 1, input_len: 65, feature_len: 9, ..Default::default() };
        assert!(is_target(&target));
        assert!(!is_target(&Collection { usage_page: 0xFF02, ..target.clone() }));
        assert!(!is_target(&Collection { usage: 2, ..target.clone() }));
        assert!(!is_target(&Collection { input_len: 64, ..target.clone() }));
        assert!(!is_target(&Collection { feature_len: 65, ..target.clone() }));
        assert!(!is_target(&Collection { pid: 0x107C, ..target }));
    }

    #[test]
    fn a_dongle_with_no_channel_is_listed_with_no_data() {
        let p = AtkMouse;
        assert!(p.handles(0x373B, 0x10F0) && !p.handles(0x373B, 0x107C) && !p.handles(0x373B, 0xF010));
        let all = [Collection { path: "fake".into(), vid: 0x373B, pid: 0x10F0, usage_page: 0x0001, usage: 0x0002, ..Default::default() }];
        let found = provider().discover(&all);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key.as_str(), found[0].reading.status, found[0].reading.percent), ("atk:1k-paw", Status::NoData, None));
        assert!(provider().discover(&[]).is_empty());
    }
}
