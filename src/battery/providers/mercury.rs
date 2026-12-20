// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/MercuryProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! ATK Mercury I / M1: receiver revision 0005 and headset version 0007. The AA protocol was
//! mapped upstream from the firmware and checked on the device at three charge levels. AA 03
//! reads four bytes of RAM through the dongle, after the version and the pointer to the power
//! structure have been checked. The addresses belong to this revision only. Every question
//! goes through `hid::feature`.

use crate::battery::hid::{self, Collection};
use crate::battery::{known, Entry, Kind, Origin, Reading, Standalone};
use std::time::Duration;

const VID: u16 = 0x373B;
const PID: u16 = 0x107C;
const REPORT_LENGTH: usize = 64;
const POWER_POINTER_ADDRESS: u32 = 0x0100_FE94;
const EXPECTED_POWER_POINTER: u32 = 0x0100_FE5C;
const CAPACITY_ADDRESS: u32 = 0x0100_FE78;

pub fn provider() -> Box<dyn Standalone> {
    Box::new(Mercury)
}

struct Mercury;

impl Standalone for Mercury {
    fn name(&self) -> &'static str {
        "ATK Mercury"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        vid == VID && pid == PID
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        let claimed: Vec<&Collection> = all.iter().filter(|c| c.vid == VID && c.pid == PID).collect();
        if claimed.is_empty() {
            return Vec::new();
        }
        let mut e = Entry::new("atk:mercury", "ATK Mercury I / M1", read(&claimed));
        e.hardware_id = known::id(VID, PID);
        e.provider = "ATK Mercury";
        e.kind = Kind::Headset;
        e.origin = Origin::Dongle;
        vec![e]
    }
}

fn is_target(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && c.version == 0x0005 && c.usage_page == 0xFF22 && c.usage == 1 && c.feature_len == REPORT_LENGTH && c.path.to_ascii_lowercase().contains("&mi_00&col02")
}

fn read(claimed: &[&Collection]) -> Reading {
    let targets: Vec<&Collection> = claimed.iter().copied().filter(|c| is_target(c)).collect();
    // Exactly one, or nothing is asked: two would mean guessing which to write to.
    let &[target] = targets.as_slice() else {
        return Reading::no_data("requires one Mercury receiver 0005 with channel FF22/1");
    };
    read_battery(&mut |request: &[u8]| hid::feature(target, request, Duration::from_millis(300), &|_: &[u8]| false, 1))
}

/// The three fixed questions, each one only if the one before checked out. The way to ask is
/// handed in so the sequence and where it stops can be tested without hardware.
fn read_battery(query: &mut dyn FnMut(&[u8]) -> Option<Vec<u8>>) -> Reading {
    let mut version_request = [0u8; REPORT_LENGTH];
    version_request[0] = 0xAA;
    version_request[1] = 0x01;
    let Some(version) = query(&version_request) else {
        return Reading::no_data("headset did not respond or queries are disabled");
    };
    if version.len() != REPORT_LENGTH || version[..6] != [0xAA, 1, 0, 0, 0, 7] {
        return Reading::no_data("headset version differs from 0007");
    }

    if parse_memory(query(&memory_request(POWER_POINTER_ADDRESS)).as_deref()) != Some(EXPECTED_POWER_POINTER) {
        return Reading::no_data("battery layout could not be verified");
    }

    match parse_memory(query(&memory_request(CAPACITY_ADDRESS)).as_deref()) {
        Some(percent) if percent <= 100 => Reading::percentage(percent as i32),
        _ => Reading::no_data("capacity missing or out of range"),
    }
}

/// AA 03: read 4 bytes at a big-endian address.
fn memory_request(address: u32) -> [u8; REPORT_LENGTH] {
    let mut request = [0u8; REPORT_LENGTH];
    request[0] = 0xAA;
    request[1] = 0x03;
    request[3] = 1;
    request[4] = 4;
    request[5..9].copy_from_slice(&address.to_be_bytes());
    request
}

/// The four bytes read, little-endian; nothing unless the answer is whole and says it holds four.
fn parse_memory(reply: Option<&[u8]>) -> Option<u32> {
    let r = reply?;
    (r.len() == REPORT_LENGTH && r[0] == 0xAA && r[1] == 0x03 && r[2] == 4).then(|| u32::from_le_bytes([r[3], r[4], r[5], r[6]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    fn version_reply() -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[0] = 0xAA;
        r[1] = 1;
        r[5] = 7;
        r
    }

    fn memory_reply(value: u32) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[..3].copy_from_slice(&[0xAA, 3, 4]);
        r[3..7].copy_from_slice(&value.to_le_bytes());
        r
    }

    fn pointer_reply() -> Vec<u8> {
        memory_reply(0x0100_FE5C)
    }

    fn collection(version: u16, path: &str, feature_len: usize) -> Collection {
        Collection { path: path.into(), vid: 0x373B, pid: 0x107C, version, usage_page: 0xFF22, usage: 1, feature_len, ..Default::default() }
    }

    /// Plays back the given answers, and returns the reading with every question asked.
    fn run(replies: Vec<Option<Vec<u8>>>) -> (Reading, Vec<Vec<u8>>) {
        let mut replies = replies.into_iter();
        let mut asked: Vec<Vec<u8>> = Vec::new();
        let reading = read_battery(&mut |request: &[u8]| {
            asked.push(request.to_vec());
            replies.next().expect("a question nobody expected")
        });
        (reading, asked)
    }

    fn stops_after(replies: Vec<Option<Vec<u8>>>, questions: usize) -> bool {
        let (reading, asked) = run(replies);
        reading.status == Status::NoData && reading.percent.is_none() && asked.len() == questions
    }

    #[test]
    fn the_capacity_is_read_with_three_fixed_questions() {
        let mut expected_version = [0u8; 64];
        expected_version[..2].copy_from_slice(&[0xAA, 1]);
        let mut expected_pointer = [0u8; 64];
        expected_pointer[..9].copy_from_slice(&[0xAA, 3, 0, 1, 4, 1, 0, 0xFE, 0x94]);
        let mut expected_capacity = expected_pointer;
        expected_capacity[8] = 0x78;
        for capacity in [100u32, 93, 89, 0] {
            let (reading, asked) = run(vec![Some(version_reply()), Some(pointer_reply()), Some(memory_reply(capacity))]);
            assert_eq!((reading.status, reading.percent, reading.charge_text), (Status::Ok, Some(capacity as u8), None));
            assert_eq!(asked, [expected_version.to_vec(), expected_pointer.to_vec(), expected_capacity.to_vec()]);
        }
    }

    #[test]
    fn the_reading_stops_at_the_first_thing_that_does_not_check_out() {
        // No answer about the version, a different version, a cut-off one, another command.
        assert!(stops_after(vec![None], 1));
        let mut wrong_version = version_reply();
        wrong_version[5] = 8;
        assert!(stops_after(vec![Some(wrong_version)], 1));
        assert!(stops_after(vec![Some(version_reply()[..6].to_vec())], 1));
        let mut wrong_header = version_reply();
        wrong_header[1] = 3;
        assert!(stops_after(vec![Some(wrong_header)], 1));
        // A different pointer, no pointer, a pointer answer with the wrong count.
        assert!(stops_after(vec![Some(version_reply()), Some(memory_reply(0x0100_FE60))], 2));
        assert!(stops_after(vec![Some(version_reply()), None], 2));
        let mut wrong_count = pointer_reply();
        wrong_count[2] = 3;
        assert!(stops_after(vec![Some(version_reply()), Some(wrong_count)], 2));
    }

    #[test]
    fn a_capacity_that_is_missing_or_out_of_range_is_no_data() {
        assert!(stops_after(vec![Some(version_reply()), Some(pointer_reply()), None], 3));
        assert!(stops_after(vec![Some(version_reply()), Some(pointer_reply()), Some(memory_reply(101))], 3));
        assert!(stops_after(vec![Some(version_reply()), Some(pointer_reply()), Some(memory_reply(255))], 3));
        // All four bytes count: 0x01000059 is not 89%.
        assert!(stops_after(vec![Some(version_reply()), Some(pointer_reply()), Some(memory_reply(0x0100_0059))], 3));
        assert!(stops_after(vec![Some(version_reply()), Some(pointer_reply()), Some(memory_reply(u32::MAX))], 3));
    }

    #[test]
    fn a_memory_answer_must_be_whole() {
        assert_eq!(parse_memory(Some(pointer_reply().as_slice())), Some(0x0100_FE5C));
        assert_eq!(parse_memory(Some(&pointer_reply()[..7])), None);
        let empty: &[u8] = &[];
        assert_eq!(parse_memory(Some(empty)), None);
        assert_eq!(parse_memory(None), None);
        // Whatever follows the four bytes it says it holds is ignored.
        let mut padded = memory_reply(89);
        padded[7..].fill(0xFF);
        assert_eq!(parse_memory(Some(padded.as_slice())), Some(89));
    }

    #[test]
    fn only_the_known_receiver_revision_and_channel_are_asked() {
        let target = collection(5, "fake&mi_00&col02", 64);
        assert!(is_target(&target));
        assert!(is_target(&collection(5, "FAKE&MI_00&COL02", 64)));
        assert!(!is_target(&collection(6, "fake&mi_00&col02", 64)));
        assert!(!is_target(&collection(5, "fake&mi_00&col03", 64)));
        assert!(!is_target(&collection(5, "fake&mi_00&col02", 65)));
        let mut mercury = provider();
        assert!(mercury.handles(0x373B, 0x107C) && !mercury.handles(0x373B, 0x10F0));
        // Not connected: no device at all.
        assert!(mercury.discover(&[]).is_empty());
        // Two receivers that both fit: no data, and nothing is sent to either.
        let sent = hid::sent();
        let found = mercury.discover(&[target.clone(), target]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key.as_str(), found[0].reading.status, found[0].kind), ("atk:mercury", Status::NoData, Kind::Headset));
        // The wrong revision alone: listed, with no data, and still nothing sent.
        let found = mercury.discover(&[collection(6, "fake&mi_00&col02", 64)]);
        assert_eq!((found.len(), found[0].reading.status), (1, Status::NoData));
        assert_eq!(hid::sent(), sent);
    }
}
