// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/BeiyingReceiverProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// The frame format is documented by Wireless-Device-Battery-Monitor (GPL-3.0,
// https://github.com/oissevalt/Wireless-Device-Battery-Monitor, src/drivers/aula.cpp, from a
// USB capture of AULA Hub). Only the format is used; the code is Joule's own.

//! Keyboards on the Beiying Tech "8K Wireless Receiver" (372E:106C): checked on a GravaStar
//! Mercury K98 Pro; the AULA HERO 68 Air ships with the same receiver. GravaStar's own web app
//! asks for the battery with these same frames.
//!
//! The receiver talks on collection FF60/0061 with acknowledged 20-byte frames:
//!
//! ```text
//! [0] 09 (report ID)  [1] 66  [2] 05  [3] frame index 1..5  [4] frame type
//! type 0E = data (14 payload bytes at 5..18, byte 19 = sum of bytes 1..18),
//! 00 = ACK, 08 = trailer from the host, 07 = trailer from the keyboard.
//! ```
//!
//! The top bits of bytes 2, 3 and 4 form a 3-bit counter, one step for each frame. A message is
//! 4 data frames (56 bytes) and a trailer; the host's trailer carries `0xFF - sum(message)` at
//! byte 12 and the sum of bytes 1..12 at byte 13. Every data and trailer frame is acknowledged
//! by the other side: bytes 2..4 echoed with the type cleared (the counter bit kept), and
//! byte 5 = the sum of bytes 1..4.
//!
//! The battery question (read-only) is the message `09 87 00 00 01 00`. The keyboard answers
//! with a message whose payload is `87 00 00 01 00 02 <level> <flags>`, or pushes
//! `FE 05 <level> <flags>` by itself; flags 0x10 = charging on the cable. Right after waking it
//! may answer `87 00 00 01 00 00` (no level yet), which stays "no data". An asleep keyboard
//! doesn't acknowledge the first frame, so the reading stops after one write.
//!
//! A reading writes 5 frames of question and 5 ACKs for the answer, one at a time, each waiting
//! for its reply, through `hid::Request`. Nothing is sent twice: a frame with no ACK ends the
//! reading with "no data" (the keyboard resends its own frames, so a lost one still arrives).

use crate::battery::hid::{self, Collection};
use crate::battery::known;
use crate::battery::{Entry, Kind, Origin, Reading, Standalone};
use std::time::Duration;

const VID: u16 = 0x372E;
const PID: u16 = 0x106C;
const FRAME_LEN: usize = 20;
const REPORT_ID: u8 = 0x09;
const MAGIC: u8 = 0x66;
const CHANNEL: u8 = 0x05;
const TYPE_DATA: u8 = 0x0E;
const TYPE_ACK: u8 = 0x00;
const TYPE_HOST_TRAILER: u8 = 0x08;
const TYPE_DEVICE_TRAILER: u8 = 0x07;
const BATTERY_COMMAND: u8 = 0x87;
const PUSH_COMMAND: u8 = 0xFE;
const MESSAGE_LEN: usize = 56;
const PAYLOAD_PER_FRAME: usize = 14;
const DATA_FRAMES: u8 = 4;
const FRAME_TIMEOUT: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub(crate) fn is_target(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && c.usage_page == 0xFF60 && c.usage == 0x0061 && c.input_len == FRAME_LEN && c.output_len == FRAME_LEN
}

/// The sum of bytes `from..to`, wrapping.
fn sum(b: &[u8], from: usize, to: usize) -> u8 {
    b[from..to].iter().fold(0u8, |s, x| s.wrapping_add(*x))
}

pub(crate) fn battery_question() -> [u8; MESSAGE_LEN] {
    let mut message = [0u8; MESSAGE_LEN];
    message[0] = 0x09;
    message[1] = BATTERY_COMMAND;
    message[4] = 0x01;
    message
}

fn header(counter: u8, index: u8, kind: u8) -> [u8; FRAME_LEN] {
    let bit = |mask: u8| if counter & mask != 0 { 0x80 } else { 0 };
    let mut f = [0u8; FRAME_LEN];
    f[0] = REPORT_ID;
    f[1] = MAGIC;
    f[2] = CHANNEL | bit(4);
    f[3] = index | bit(2);
    f[4] = kind | bit(1);
    f
}

/// Data frame `index` (1 to 4) of a 56-byte message.
pub(crate) fn data_frame(counter: u8, index: u8, message: &[u8; MESSAGE_LEN]) -> [u8; FRAME_LEN] {
    let mut f = header(counter, index, TYPE_DATA);
    let from = (index as usize - 1) * PAYLOAD_PER_FRAME;
    f[5..19].copy_from_slice(&message[from..from + PAYLOAD_PER_FRAME]);
    f[19] = sum(&f, 1, 19);
    f
}

pub(crate) fn host_trailer(counter: u8, message: &[u8; MESSAGE_LEN]) -> [u8; FRAME_LEN] {
    let mut f = header(counter, 5, TYPE_HOST_TRAILER);
    f[12] = 0xFF - sum(message, 0, message.len());
    f[13] = sum(&f, 1, 13);
    f
}

/// The ACK for a frame the keyboard sent. Only ever built for a frame already checked.
pub(crate) fn ack(frame: &[u8]) -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = REPORT_ID;
    f[1] = MAGIC;
    if frame.len() >= 5 {
        f[2] = frame[2];
        f[3] = frame[3];
        f[4] = frame[4] & 0x80;
    }
    f[5] = sum(&f, 1, 5);
    f
}

fn is_frame(r: &[u8]) -> bool {
    r.len() >= FRAME_LEN && r[0] == REPORT_ID && r[1] == MAGIC
}

pub(crate) fn is_ack_for(r: &[u8], sent: &[u8; FRAME_LEN]) -> bool {
    is_frame(r) && (r[4] & 0x7F) == TYPE_ACK && r[2] == sent[2] && r[3] == sent[3] && (r[4] & 0x80) == (sent[4] & 0x80) && r[5] == sum(r, 1, 5)
}

pub(crate) fn is_device_data(r: &[u8], index: u8) -> bool {
    is_frame(r) && (r[4] & 0x7F) == TYPE_DATA && (r[3] & 0x7F) == index && r[19] == sum(r, 1, 19)
}

pub(crate) fn is_device_trailer(r: &[u8]) -> bool {
    is_frame(r) && (r[4] & 0x7F) == TYPE_DEVICE_TRAILER
}

/// The level from the first data frame of a keyboard message: the battery answer or the
/// keyboard's own push. None when it is neither, or out of range (a level of 0 included).
pub(crate) fn parse_first_frame(r: &[u8]) -> Option<Battery> {
    if !is_device_data(r, 1) {
        return None;
    }
    if r[5] == BATTERY_COMMAND && r[10] == 0x02 && (1..=100).contains(&r[11]) {
        return Some(Battery { percent: r[11], charging: r[12] & 0x10 != 0 });
    }
    if r[5] == PUSH_COMMAND && r[6] == 0x05 && (1..=100).contains(&r[7]) {
        return Some(Battery { percent: r[7], charging: r[8] & 0x10 != 0 });
    }
    None
}

fn to_reading(b: Battery) -> Reading {
    Reading::percentage(b.percent as i32).charge(if b.charging { "charging" } else { "" })
}

fn asleep() -> Reading {
    Reading::no_data("the receiver didn't answer; the request may not be permitted or the keyboard may be asleep")
}

/// The whole exchange. `ask` writes one frame and waits for a report the test accepts (None =
/// nothing came). With no test the frame closes the exchange and nothing is waited for. It is
/// passed in so the sequence can be tested without hardware.
pub(crate) fn read_battery(mut ask: impl FnMut(&[u8], Option<&dyn Fn(&[u8]) -> bool>) -> Option<Vec<u8>>) -> Reading {
    let question = battery_question();

    // The question: 4 data frames, each waits for its ACK.
    let mut counter = 1u8;
    for index in 1..=DATA_FRAMES {
        let frame = data_frame(counter, index, &question);
        let is_ack: &dyn Fn(&[u8]) -> bool = &|r: &[u8]| is_ack_for(r, &frame);
        if ask(&frame, Some(is_ack)).is_none() {
            return asleep();
        }
        counter = (counter + 1) & 7;
    }

    // The trailer. Its ACK is skipped: what matters is the first frame of the keyboard's
    // answer, which comes right after it.
    let is_first: &dyn Fn(&[u8]) -> bool = &|r: &[u8]| is_device_data(r, 1);
    let Some(mut reply) = ask(&host_trailer(counter, &question), Some(is_first)) else {
        return asleep();
    };
    let battery = parse_first_frame(&reply);

    // ACK every frame of the answer, waiting each time for the next one; the keyboard's
    // trailer gets the last ACK.
    for next in 2..=DATA_FRAMES + 1 {
        let is_next: &dyn Fn(&[u8]) -> bool = &|r: &[u8]| if next <= DATA_FRAMES { is_device_data(r, next) } else { is_device_trailer(r) };
        match ask(&ack(&reply), Some(is_next)) {
            Some(r) => reply = r,
            None => return battery.map_or_else(asleep, to_reading),
        }
    }
    // Closes the exchange: nothing more is expected.
    ask(&ack(&reply), None);

    battery.map_or_else(|| Reading::no_data("the keyboard answered without a battery level"), to_reading)
}

fn read(claimed: &[&Collection]) -> Reading {
    let Some(target) = claimed.iter().copied().find(|c| is_target(c)) else {
        return Reading::no_data("couldn't find the receiver's FF60 channel");
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return Reading::no_data("the battery channel didn't open");
    };
    read_battery(|frame, is_reply| match is_reply {
        Some(is_reply) => session.ask(target, frame, is_reply, FRAME_TIMEOUT),
        // The last ACK: no reply follows it, so it goes out without the 400 ms wait.
        None => session.ask(target, frame, &|_: &[u8]| false, Duration::ZERO),
    })
}

struct Beiying;

pub fn provider() -> Box<dyn Standalone> {
    Box::new(Beiying)
}

impl Standalone for Beiying {
    fn name(&self) -> &'static str {
        "Beiying 8K receiver"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        vid == VID && pid == PID
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        let claimed: Vec<&Collection> = all.iter().filter(|c| c.vid == VID && c.pid == PID).collect();
        if claimed.is_empty() {
            return Vec::new();
        }
        let mut e = Entry::new("beiying:8k", "Keyboard on 8K Wireless Receiver", read(&claimed));
        e.hardware_id = known::id(VID, PID);
        e.provider = "Beiying 8K receiver";
        e.kind = Kind::Keyboard;
        e.origin = Origin::Dongle;
        vec![e]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;
    use std::collections::VecDeque;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// The first 14 bytes of a message from the keyboard.
    fn msg(head: &[u8]) -> [u8; 14] {
        let mut m = [0u8; 14];
        m[..head.len()].copy_from_slice(head);
        m
    }

    fn keyboard_data(index: u8, payload: [u8; 14]) -> Vec<u8> {
        let mut f = vec![0u8; 20];
        f[..5].copy_from_slice(&[0x09, 0x66, 0x05, index, 0x0E]);
        f[5..19].copy_from_slice(&payload);
        f[19] = sum(&f, 1, 19);
        f
    }

    fn keyboard_trailer() -> Vec<u8> {
        let mut f = vec![0u8; 20];
        f[..5].copy_from_slice(&[0x09, 0x66, 0x05, 0x05, 0x07]);
        f
    }

    /// The ACK the keyboard gives for a frame from the host.
    fn acked(frame: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 20];
        f[..5].copy_from_slice(&[0x09, 0x66, frame[2], frame[3], frame[4] & 0x80]);
        f[5] = sum(&f, 1, 5);
        f
    }

    #[test]
    fn the_question_is_09_87_00_00_01_and_nothing_else() {
        let q = battery_question();
        assert_eq!(q.len(), 56);
        assert_eq!(q[..5], [0x09, 0x87, 0x00, 0x00, 0x01]);
        assert!(q[5..].iter().all(|b| *b == 0));
    }

    #[test]
    fn frames_carry_the_counter_in_their_top_bits_and_a_sum_at_the_end() {
        let q = battery_question();
        let first = data_frame(1, 1, &q);
        assert_eq!(first[..7], [0x09, 0x66, 0x05, 0x01, 0x8E, 0x09, 0x87]);
        assert_eq!(first[19], sum(&first, 1, 19));
        let fourth = data_frame(4, 4, &q);
        assert_eq!(fourth[2..5], [0x85, 0x04, 0x0E]);
        // The trailer: 0xFF minus the sum of the message, then the sum of bytes 1..12.
        let trailer = host_trailer(5, &q);
        assert_eq!((trailer[3], trailer[4] & 0x7F, trailer[12]), (0x05, 0x08, 0xFF - 0x91));
        assert_eq!(trailer[13], sum(&trailer, 1, 13));
    }

    #[test]
    fn an_ack_echoes_the_frame_with_its_type_cleared() {
        let q = battery_question();
        let first = data_frame(1, 1, &q);
        let a = ack(&first);
        assert_eq!(a[..6], [0x09, 0x66, first[2], first[3], 0x80, sum(&a, 1, 5)]);
        assert!(a[6..].iter().all(|b| *b == 0));
        assert!(is_ack_for(&a, &first));
        assert!(!is_ack_for(&a, &data_frame(2, 2, &q)));
        // A real ACK from a K98 Pro for frame 1.
        assert!(is_ack_for(&hex("0966050180EC0000000000000000000000000000"), &first));
        assert!(!is_ack_for(&[], &first) && !is_ack_for(&a[..10], &first));
    }

    #[test]
    fn real_frames_from_a_k98_pro_give_96_percent() {
        let answer = hex("096605018E8700000100026000000000000000E4");
        assert_eq!(answer.len(), 20);
        assert_eq!(parse_first_frame(&answer), Some(Battery { percent: 96, charging: false }));
        // The keyboard's own push, FE 05.
        let push = hex("096605010EFE05600000000000000000000000DD");
        assert_eq!(parse_first_frame(&push).map(|b| b.percent), Some(96));
        // Right after waking it answers with no level yet: that is not a reading.
        assert_eq!(parse_first_frame(&hex("096685818E870000010000000000000000000082")), None);
    }

    #[test]
    fn the_answer_gives_the_level_and_whether_it_is_charging() {
        let reply = keyboard_data(1, msg(&[0x87, 0, 0, 1, 0, 2, 76, 0x00]));
        assert_eq!(parse_first_frame(&reply), Some(Battery { percent: 76, charging: false }));
        assert_eq!(parse_first_frame(&keyboard_data(1, msg(&[0x87, 0, 0, 1, 0, 2, 76, 0x10]))), Some(Battery { percent: 76, charging: true }));
        assert_eq!(parse_first_frame(&keyboard_data(1, msg(&[0xFE, 0x05, 55, 0x00]))).map(|b| b.percent), Some(55));
    }

    #[test]
    fn a_level_of_0_or_above_100_is_no_data() {
        for level in [0u8, 101, 0xFF] {
            assert_eq!(parse_first_frame(&keyboard_data(1, msg(&[0x87, 0, 0, 1, 0, 2, level, 0]))), None, "{level}");
            assert_eq!(parse_first_frame(&keyboard_data(1, msg(&[0xFE, 0x05, level, 0]))), None, "{level}");
        }
    }

    #[test]
    fn a_damaged_or_misplaced_frame_is_no_data() {
        let mut damaged = keyboard_data(1, msg(&[0x87, 0, 0, 1, 0, 2, 76, 0]));
        damaged[19] = damaged[19].wrapping_add(1);
        assert_eq!(parse_first_frame(&damaged), None);
        // Frame 2 is not the first one, and garbage is nothing at all.
        assert_eq!(parse_first_frame(&keyboard_data(2, msg(&[0x87, 0, 0, 1, 0, 2, 76, 0]))), None);
        assert_eq!(parse_first_frame(&[0xFF; 20]), None);
        assert_eq!(parse_first_frame(&[0x09, 0x66, 0x05]), None);
        assert_eq!(parse_first_frame(&[]), None);
    }

    /// A made-up keyboard that follows the protocol. `answers_until` is the last data frame of
    /// its answer it sends before going quiet (5 = all of it, trailer included).
    fn exchange(answer: [u8; 14], answers_until: u8) -> (Reading, usize) {
        let mut writes = 0;
        let mut keyboard: VecDeque<Vec<u8>> = VecDeque::new();
        let reading = read_battery(|frame, is_reply| {
            writes += 1;
            let (kind, index) = (frame[4] & 0x7F, frame[3] & 0x7F);
            if kind == 0x0E {
                keyboard.push_back(acked(frame));
            } else if kind == 0x08 {
                keyboard.push_back(acked(frame));
                keyboard.push_back(keyboard_data(1, answer));
            } else if kind == 0x00 && index < 4 && index < answers_until {
                keyboard.push_back(keyboard_data(index + 1, [0u8; 14]));
            } else if kind == 0x00 && index == 4 && answers_until > 4 {
                keyboard.push_back(keyboard_trailer());
            }
            let is_reply = is_reply?;
            while let Some(r) = keyboard.pop_front() {
                if is_reply(&r) {
                    return Some(r);
                }
            }
            None
        });
        (reading, writes)
    }

    #[test]
    fn a_whole_exchange_takes_ten_writes() {
        let (reading, writes) = exchange(msg(&[0x87, 0, 0, 1, 0, 2, 76, 0x10]), 5);
        assert_eq!((reading.status, reading.percent, reading.charge_text.as_deref()), (Status::Ok, Some(76), Some("charging")));
        // 5 frames of question and 5 ACKs.
        assert_eq!(writes, 10);
    }

    #[test]
    fn an_asleep_keyboard_stops_the_reading_at_the_first_write() {
        let mut writes = 0;
        let reading = read_battery(|_, _| {
            writes += 1;
            None
        });
        assert_eq!((reading.status, reading.percent), (Status::NoData, None));
        assert_eq!(writes, 1);
    }

    #[test]
    fn a_level_already_read_survives_an_answer_cut_short() {
        let (reading, writes) = exchange(msg(&[0x87, 0, 0, 1, 0, 2, 76, 0]), 2);
        assert_eq!((reading.status, reading.percent, reading.charge_text), (Status::Ok, Some(76), None));
        // 5 of question, the ACK that got frame 2, and the ACK nothing answered.
        assert_eq!(writes, 7);
    }

    #[test]
    fn an_answer_without_a_level_is_no_data() {
        let (reading, writes) = exchange(msg(&[0x87, 0, 0, 1, 0, 0]), 5);
        assert_eq!((reading.status, reading.percent), (Status::NoData, None));
        assert_eq!(writes, 10);
    }

    #[test]
    fn only_ff60_usage_61_with_20_byte_reports_is_the_channel() {
        let target = Collection { vid: 0x372E, pid: 0x106C, usage_page: 0xFF60, usage: 0x0061, input_len: 20, output_len: 20, ..Default::default() };
        assert!(is_target(&target));
        assert!(!is_target(&Collection { usage: 0x0062, ..target.clone() }));
        assert!(!is_target(&Collection { output_len: 64, ..target.clone() }));
        assert!(!is_target(&Collection { pid: 0x1014, ..target }));
        // A receiver with no such collection is listed, with no data.
        let all = [Collection { vid: 0x372E, pid: 0x106C, usage_page: 0x0001, usage: 0x0006, ..Default::default() }];
        let found = provider().discover(&all);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key.as_str(), found[0].reading.status, found[0].kind), ("beiying:8k", Status::NoData, Kind::Keyboard));
        assert!(provider().discover(&[]).is_empty());
    }
}
