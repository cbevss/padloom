// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/LogitechProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
//
// Upstream credit carried by the C# file: the HID++ format and the receiver list follow
// Solaar (https://github.com/pwr-Solaar/Solaar, base_usb.py; format only, no code copied).
// The headset table and voltage curves follow HeadsetControl
// (https://github.com/Sapd/HeadsetControl, lib/devices/logitech_*.hpp).

//! Logitech devices behind Unifying, Bolt, Lightspeed and Nano receivers, over HID++ 2.0,
//! and Logitech headsets that speak HID++ directly.
//!
//! The format:
//!   short question = 10 <slot> <feature index> <function<<4 | swid> p0 p1 p2
//!   reply          = 10|11 <slot> <index> <function|swid> data...
//!   2.0 error      = .. <slot> FF <index> <function|swid> <code>
//!   1.0 error      = 10 <slot> 8F <index> <function|swid> <code> (from the receiver)
//! Feature 0x0000 (root, index 0) turns a feature number into its index on that device.
//! Battery is 0x1004 (unified), 0x1000 (status) or 0x1001 (voltage), in that order.
//!
//! How much is asked in one reading: one question for each slot from 1 to 6. The first time a
//! device answers, a few more to find its battery index and name; that is then remembered, and
//! every later reading is back to one question a slot. An empty slot or a sleeping device gets
//! an error straight from the receiver, without disturbing the device.

use crate::battery::hid::{self, Collection};
use crate::battery::{known, Entry, Kind, Origin, Reading, Standalone, Status};
use std::collections::HashMap;
use std::time::Duration;

const VID: u16 = 0x046D;
const SOFTWARE_ID: u8 = 0x0D;
const SLOTS: u8 = 6;

const FEATURE_NAME: u16 = 0x0005;
const FEATURE_UNIFIED: u16 = 0x1004;
const FEATURE_STATUS: u16 = 0x1000;
const FEATURE_VOLTAGE: u16 = 0x1001;

// HID++ 1.0 error codes the receiver gives back for a slot.
const ERR_INVALID_SUB_ID: u8 = 0x01; // a HID++ 1.0 device
const ERR_CONNECT_FAILED: u8 = 0x04;
const ERR_UNKNOWN_DEVICE: u8 = 0x08; // empty slot
const ERR_RESOURCE_ERROR: u8 = 0x09; // paired, but asleep or off

const ASK_TIMEOUT: Duration = Duration::from_millis(1500);

/// Known receivers (Solaar's list, base_usb.py).
const RECEIVERS: &[(u16, &str)] = &[
    (0xC548, "Bolt"),
    (0xC52B, "Unifying"),
    (0xC532, "Unifying"),
    (0xC539, "Lightspeed"),
    (0xC53A, "Lightspeed"),
    (0xC53D, "Lightspeed"),
    (0xC53F, "Lightspeed"),
    (0xC541, "Lightspeed"),
    (0xC545, "Lightspeed"),
    (0xC547, "Lightspeed"),
    (0xC54D, "Lightspeed"),
    // Not in Joule's list: the receiver of the PRO X Superlight 2 and newer, which Padloom's
    // mouse detection already talks to the same way.
    (0xC54F, "Lightspeed"),
    (0xC52F, "Nano"),
    (0xC518, "Nano"),
    (0xC51A, "Nano"),
    (0xC51B, "Nano"),
    (0xC521, "Nano"),
    (0xC525, "Nano"),
    (0xC526, "Nano"),
    (0xC52E, "Nano"),
    (0xC531, "Nano"),
    (0xC534, "Nano"),
    (0xC535, "Nano"),
    (0xC537, "Nano"),
];

fn receiver(pid: u16) -> Option<&'static str> {
    RECEIVERS.iter().find(|r| r.0 == pid).map(|r| r.1)
}

/// What is already known about a device in this run, so only the battery is asked.
#[derive(Clone)]
struct DeviceInfo {
    battery_index: u8,
    battery_feature: u16,
    name: String,
}

pub struct Logitech {
    known: HashMap<String, DeviceInfo>,
}

pub fn provider() -> Box<dyn Standalone> {
    Box::new(Logitech { known: HashMap::new() })
}

/// What one slot of a receiver gave.
enum Slot {
    /// The receiver itself went quiet: no point asking its other slots.
    Stop,
    Nothing,
    Found(Entry),
}

/// The answer to one HID++ question.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Reply {
    /// The bytes from offset 4 on.
    Data(Vec<u8>),
    /// A HID++ 1.0 error, from the receiver.
    Error10(u8),
    /// A HID++ 2.0 error, from the device.
    Error20(u8),
}

impl Standalone for Logitech {
    fn name(&self) -> &'static str {
        "Logitech"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        vid == VID && (receiver(pid).is_some() || headset(pid).is_some())
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        let mut found = read_headsets(all);
        let mine: Vec<&Collection> = all.iter().filter(|c| c.vid == VID && receiver(c.pid).is_some() && hid::is_vendor(c)).collect();
        if mine.is_empty() {
            return found;
        }
        // Each receiver has a short collection (0xFF00/0x0001, report 0x10). Long replies come
        // on collection 0x0002 of the same receiver, so all are listened to; questions go one
        // at a time.
        let mut shorts: Vec<&Collection> = mine.iter().copied().filter(|c| c.usage_page == 0xFF00 && c.usage == 0x0001 && c.output_len >= 7).collect();
        // Not in Joule: newer receivers have no short collection at all, only the long one,
        // and take the same question as a long report.
        for c in &mine {
            if c.input_len == 20 && c.output_len == 20 && !shorts.iter().any(|s| s.pid == c.pid) {
                shorts.push(c);
            }
        }
        shorts.sort_by_key(|c| (c.pid, c.path.to_ascii_uppercase()));
        if shorts.is_empty() {
            return found;
        }
        let Some(mut session) = hid::Request::open(&mine) else {
            crate::battery::log("Logitech: couldn't open any HID++ collection");
            return found;
        };

        let mut ordinal_by_pid: HashMap<u16, usize> = HashMap::new();
        for rx in shorts {
            let ordinal = ordinal_by_pid.entry(rx.pid).or_insert(0);
            *ordinal += 1;
            // The key is receiver + slot: moving the receiver to another port keeps it, but two
            // identical receivers swap places if they swap ports.
            let mut receiver_key = format!("logitech:{:04X}", rx.pid);
            if *ordinal > 1 {
                receiver_key.push_str(&format!("#{ordinal}"));
            }
            let before = found.len();

            for slot in 1..=SLOTS {
                match self.read_slot(&mut session, rx, slot, &format!("{receiver_key}:{slot}")) {
                    Slot::Stop => break,
                    Slot::Nothing => {}
                    Slot::Found(e) => found.push(e),
                }
            }

            if found.len() == before {
                let name = format!("Logitech {} receiver", receiver(rx.pid).unwrap_or(""));
                let reading = Reading::no_data("no device answered; move the device and refresh");
                found.push(Entry { hardware_id: rx.hardware_id(), provider: "Logitech", origin: Origin::Dongle, ..Entry::new(&receiver_key, &name, reading) });
            }
        }

        crate::battery::log(&format!("Logitech: {} questions", session.asks()));
        found
    }
}

impl Logitech {
    fn read_slot(&mut self, session: &mut hid::Request, rx: &Collection, slot: u8, key: &str) -> Slot {
        let info = match self.known.get(key) {
            Some(info) => info.clone(),
            None => {
                let fallback = format!("Logitech (slot {slot})");
                let mut index = match call(session, rx, slot, 0x00, 0, &feature(FEATURE_UNIFIED)) {
                    None => return Slot::Stop,
                    // Empty slot, or paired but asleep: nothing to show for it.
                    Some(Reply::Error10(ERR_UNKNOWN_DEVICE | ERR_RESOURCE_ERROR | ERR_CONNECT_FAILED)) => return Slot::Nothing,
                    Some(Reply::Error10(ERR_INVALID_SUB_ID)) => {
                        return Slot::Found(entry(key, rx, &fallback, Reading::no_data("older Logitech device (HID++ 1.0), not supported yet")));
                    }
                    Some(Reply::Error10(_)) | Some(Reply::Error20(_)) => return Slot::Nothing,
                    Some(Reply::Data(d)) => d[0],
                };
                let mut battery_feature = FEATURE_UNIFIED;
                for next in [FEATURE_STATUS, FEATURE_VOLTAGE] {
                    if index != 0 {
                        break;
                    }
                    let Some(Reply::Data(d)) = call(session, rx, slot, 0x00, 0, &feature(next)) else { return Slot::Nothing };
                    index = d[0];
                    battery_feature = next;
                }

                let name = read_name(session, rx, slot).unwrap_or(fallback);
                if index == 0 {
                    return Slot::Found(entry(key, rx, &name, Reading::no_data("the device doesn't report battery over HID++")));
                }
                let info = DeviceInfo { battery_index: index, battery_feature, name };
                self.known.insert(key.to_string(), info.clone());
                info
            }
        };

        let function = if info.battery_feature == FEATURE_UNIFIED { 1 } else { 0 };
        let data = match call(session, rx, slot, info.battery_index, function, &[]) {
            None => return Slot::Stop,
            // Fell asleep between finding it and now.
            Some(Reply::Error10(_)) => return Slot::Nothing,
            Some(Reply::Error20(_)) => {
                // The index changed (re-paired with another device). Found again next time.
                self.known.remove(key);
                return Slot::Nothing;
            }
            Some(Reply::Data(d)) => d,
        };

        let reading = match info.battery_feature {
            FEATURE_UNIFIED => parse_unified(&data),
            FEATURE_STATUS => parse_status(&data),
            _ => parse_voltage(&data),
        };
        Slot::Found(entry(key, rx, &info.name, reading))
    }
}

fn read_name(session: &mut hid::Request, rx: &Collection, slot: u8) -> Option<String> {
    let name_index = match call(session, rx, slot, 0x00, 0, &feature(FEATURE_NAME)) {
        Some(Reply::Data(d)) if d[0] != 0 => d[0],
        _ => return None,
    };
    let Some(Reply::Data(count)) = call(session, rx, slot, name_index, 0, &[]) else { return None };
    let length = (count[0] as usize).min(64);

    let mut chars: Vec<u8> = Vec::new();
    while chars.len() < length {
        let Some(Reply::Data(part)) = call(session, rx, slot, name_index, 1, &[chars.len() as u8]) else { break };
        let piece: Vec<u8> = part.iter().copied().take_while(|b| *b != 0).take(length - chars.len()).collect();
        if piece.is_empty() {
            break;
        }
        chars.extend(piece);
    }
    clean_name(&String::from_utf8_lossy(&chars))
}

pub(crate) fn clean_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    if name.is_empty() {
        return None;
    }
    let branded = name.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("Logitech"));
    Some(if branded { name.to_string() } else { format!("Logitech {name}") })
}

fn entry(key: &str, rx: &Collection, name: &str, reading: Reading) -> Entry {
    Entry { hardware_id: rx.hardware_id(), provider: "Logitech", kind: known::bluetooth_kind(None, name), origin: Origin::Dongle, ..Entry::new(key, name, reading) }
}

fn feature(id: u16) -> [u8; 2] {
    [(id >> 8) as u8, id as u8]
}

/// Asks one question and waits for its answer. None is silence: nothing came back in time.
fn call(session: &mut hid::Request, rx: &Collection, slot: u8, index: u8, function: u8, args: &[u8]) -> Option<Reply> {
    let short = build_request(slot, index, function, args);
    // A long-only collection takes the question as a long report: same bytes, report 0x11.
    let mut request = short.to_vec();
    if rx.output_len >= 20 {
        request.resize(20, 0);
        request[0] = 0x11;
    }
    let reply = session.ask(rx, &request, &|r: &[u8]| match_reply(&request, r).is_some(), ASK_TIMEOUT)?;
    match_reply(&request, &reply)
}

pub(crate) fn build_request(slot: u8, index: u8, function: u8, args: &[u8]) -> [u8; 7] {
    let mut r = [0u8; 7];
    r[0] = 0x10;
    r[1] = slot;
    r[2] = index;
    r[3] = (function << 4) | SOFTWARE_ID;
    let n = args.len().min(3);
    r[4..4 + n].copy_from_slice(&args[..n]);
    r
}

/// Is this report the answer to this question? Gives the data (from byte 4 on) or the error
/// code. None is a report about something else (a notification, another question).
pub(crate) fn match_reply(request: &[u8], r: &[u8]) -> Option<Reply> {
    if request.len() < 4 || r.len() < 7 || (r[0] != 0x10 && r[0] != 0x11) || r[1] != request[1] {
        return None;
    }
    if r[2] == request[2] && r[3] == request[3] {
        return Some(Reply::Data(r[4..].to_vec()));
    }
    if (r[2] == 0x8F || r[2] == 0xFF) && r[3] == request[2] && r[4] == request[3] {
        return Some(if r[2] == 0x8F { Reply::Error10(r[5]) } else { Reply::Error20(r[5]) });
    }
    None
}

/// A percentage with its note and charge state. Out of range stays "no data", as it came.
fn percent(value: i32, detail: &str, charge: Option<&str>) -> Reading {
    let reading = Reading::percentage(value);
    if reading.status != Status::Ok {
        return reading;
    }
    reading.detail(detail).charge(charge.unwrap_or(""))
}

/// 0x1004, function 1: [0] percentage, [1] level (8 full, 4 good, 2 low, 1 critical), [2] charge.
pub(crate) fn parse_unified(d: &[u8]) -> Reading {
    if d.len() < 3 {
        return Reading::no_data("short reply");
    }
    let charge = match d[2] {
        1 | 2 => Some("charging"),
        3 => Some("fully charged"),
        _ => None,
    };
    if (1..=100).contains(&d[0]) {
        return percent(d[0] as i32, "", charge);
    }
    match d[1] & 0x0F {
        8.. => Reading::coarse("FULL"),
        4.. => Reading::coarse("MEDIUM"),
        2.. => Reading::coarse("LOW"),
        1 => Reading::coarse("EMPTY"),
        0 => Reading::no_data("the device didn't report its level"),
    }
}

/// 0x1000, function 0: [0] percentage (0 is unknown), [2] state.
pub(crate) fn parse_status(d: &[u8]) -> Reading {
    if d.len() < 3 {
        return Reading::no_data("short reply");
    }
    if d[0] == 0 || d[0] > 100 {
        return Reading::no_data("the device didn't report its level");
    }
    let charge = match d[2] {
        1 | 2 | 4 => Some("charging"),
        3 => Some("fully charged"),
        _ => None,
    };
    percent(d[0] as i32, "", charge)
}

/// 0x1001, function 0: [0..1] millivolts (big-endian), [2] flags (bit 7 is charging).
pub(crate) fn parse_voltage(d: &[u8]) -> Reading {
    if d.len() < 3 {
        return Reading::no_data("short reply");
    }
    let mv = ((d[0] as i32) << 8) | d[1] as i32;
    if !(3000..=4500).contains(&mv) {
        return Reading::no_data(&format!("voltage out of range ({mv} mV)"));
    }
    let charge = if d[2] & 0x80 == 0 {
        None
    } else if d[2] & 0x03 == 1 {
        Some("fully charged")
    } else {
        Some("charging")
    };
    percent(percent_from_millivolts(mv), "estimated from voltage", charge)
}

// ---- Headsets (HeadsetControl, lib/devices/logitech_*.hpp) ----
// A Logitech headset speaks HID++ directly (index FF), with the battery feature's index already
// known for each model. The reply is the voltage: [4..5] mV, [6] = 3 charging; [2] = FF is a
// headset that is off. Each model's curve is HeadsetControl's (measured points; joined by
// straight lines here, by a spline there).

type Curve = &'static [(i32, i32)];

struct Headset {
    pid: u16,
    name: &'static str,
    index: u8,
    fn_sw: u8,
    page: u16,
    usage: u16,
    curve: Curve,
}

const CURVE_G533: Curve = &[(4200, 100), (3850, 50), (3790, 30), (3750, 20), (3680, 5), (3330, 0)];
const CURVE_G535: Curve = &[(4175, 100), (3817, 50), (3766, 30), (3730, 20), (3664, 5), (3310, 0)];
const CURVE_G633: Curve = &[(4100, 100), (3950, 80), (3850, 60), (3750, 40), (3650, 20), (3500, 10), (3300, 5), (3150, 0)];
const CURVE_GPRO: Curve = &[(4150, 100), (3830, 50), (3780, 30), (3740, 20), (3670, 5), (3320, 0)];

const fn h(pid: u16, name: &'static str, index: u8, fn_sw: u8, page: u16, usage: u16, curve: Curve) -> Headset {
    Headset { pid, name, index, fn_sw, page, usage, curve }
}

const HEADSETS: &[Headset] = &[
    h(0x0A66, "Logitech G533", 0x07, 0x01, 0xFF43, 0x0202, CURVE_G533),
    h(0x0AC4, "Logitech G535", 0x05, 0x0D, 0x000C, 0x0001, CURVE_G535),
    h(0x0A5C, "Logitech G633", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0A89, "Logitech G635", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0A5B, "Logitech G933", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0A87, "Logitech G935", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0AB5, "Logitech G733", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0AFE, "Logitech G733", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0B1F, "Logitech G733", 0x08, 0x0A, 0xFF43, 0x0202, CURVE_G633),
    h(0x0AA7, "Logitech G PRO", 0x06, 0x0D, 0xFF43, 0x0202, CURVE_GPRO),
    h(0x0AAA, "Logitech G PRO X", 0x06, 0x0D, 0xFF43, 0x0202, CURVE_GPRO),
    h(0x0ABA, "Logitech G PRO X", 0x06, 0x0D, 0xFF43, 0x0202, CURVE_GPRO),
    h(0x0AFB, "Logitech G PRO X 2", 0x06, 0x0D, 0xFF43, 0x0202, CURVE_GPRO),
    h(0x0AFC, "Logitech G PRO X 2", 0x06, 0x0D, 0xFF43, 0x0202, CURVE_GPRO),
];

fn headset(pid: u16) -> Option<&'static Headset> {
    HEADSETS.iter().find(|s| s.pid == pid)
}

fn read_headsets(all: &[Collection]) -> Vec<Entry> {
    let mut pids: Vec<u16> = Vec::new();
    for c in all.iter().filter(|c| c.vid == VID && headset(c.pid).is_some()) {
        if !pids.contains(&c.pid) {
            pids.push(c.pid);
        }
    }
    let mut found = Vec::new();
    for pid in pids {
        let Some(spec) = headset(pid) else { continue };
        let target = all.iter().find(|c| c.vid == VID && c.pid == pid && hid::can_ask(c) && c.usage_page == spec.page && c.usage == spec.usage && c.output_len >= 20 && c.input_len > 0);
        let reading = match target {
            None => Reading::no_data("couldn't find this headset's battery channel"),
            Some(target) => {
                let request = [0x11, 0xFF, spec.index, spec.fn_sw];
                let (index, fn_sw) = (spec.index, spec.fn_sw);
                let is_reply = move |r: &[u8]| r.len() >= 7 && (r[0] == 0x10 || r[0] == 0x11) && r[1] == 0xFF && ((r[2] == index && r[3] == fn_sw) || r[2] == 0xFF || r[2] == 0x8F);
                let reply = hid::Request::open(&[target]).and_then(|mut session| session.ask(target, &request, &is_reply, ASK_TIMEOUT));
                match reply {
                    None => Reading::no_data("didn't answer; turn the headset on and refresh"),
                    Some(r) => parse_headset(&r, spec.curve).unwrap_or_else(|| Reading::no_data("headset off or far from the receiver; turn it on and refresh")),
                }
            }
        };
        found.push(Entry { hardware_id: known::id(VID, pid), provider: "Logitech", kind: Kind::Headset, origin: Origin::Dongle, ..Entry::new(&format!("logitech:{pid:04X}"), spec.name, reading) });
    }
    found
}

/// None is a headset that is off (the receiver answers FF/8F in place of the index).
pub(crate) fn parse_headset(r: &[u8], curve: &[(i32, i32)]) -> Option<Reading> {
    if r.len() < 7 || r[2] == 0xFF || r[2] == 0x8F {
        return None;
    }
    let mv = ((r[4] as i32) << 8) | r[5] as i32;
    if mv < curve.last()?.0 || mv > 4500 {
        return None;
    }
    Some(percent(interpolate(mv, curve), "estimated from voltage", (r[6] == 0x03).then_some("charging")))
}

/// The percentage for a voltage on a curve of (millivolts, percent) points, highest first.
pub(crate) fn interpolate(mv: i32, curve: &[(i32, i32)]) -> i32 {
    let (Some(top), Some(bottom)) = (curve.first(), curve.last()) else { return -1 };
    if mv >= top.0 {
        return top.1;
    }
    for pair in curve.windows(2) {
        let ((hi_mv, hi_pct), (lo_mv, lo_pct)) = (pair[0], pair[1]);
        if mv >= lo_mv {
            // Halves round to even, as Joule's Math.Round does.
            return (lo_pct as f64 + (mv - lo_mv) as f64 * (hi_pct - lo_pct) as f64 / (hi_mv - lo_mv) as f64).round_ties_even() as i32;
        }
    }
    bottom.1
}

// An average Li-ion cell curve; if a value looks off on a real device, this is the table to
// calibrate (per model, if need be).
const CURVE: Curve = &[(4150, 100), (4050, 90), (3970, 80), (3900, 70), (3840, 60), (3800, 50), (3770, 40), (3740, 30), (3710, 20), (3670, 10), (3620, 5), (3500, 0)];

/// Shared with the Razer Nari, which also reports a voltage.
pub(crate) fn percent_from_millivolts(mv: i32) -> i32 {
    interpolate(mv, CURVE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_carries_the_slot_the_index_and_the_function() {
        assert_eq!(build_request(2, 0x00, 0, &[0x10, 0x04]), [0x10, 0x02, 0x00, 0x0D, 0x10, 0x04, 0x00]);
        assert_eq!(build_request(1, 0x08, 1, &[])[3], 0x1D);
        // No more than three parameters fit.
        assert_eq!(build_request(1, 0x08, 1, &[1, 2, 3, 4])[4..], [1, 2, 3]);
    }

    #[test]
    fn only_the_answer_to_the_question_is_taken() {
        let ask = build_request(2, 0x00, 0, &[0x10, 0x04]);
        let long = [0x11, 0x02, 0x00, 0x0D, 0x06, 0x00, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(matches!(match_reply(&ask, &long), Some(Reply::Data(d)) if d[0] == 0x06 && d.len() == 16));
        // An error from the receiver (1.0) and one from the device (2.0).
        assert_eq!(match_reply(&ask, &[0x10, 0x02, 0x8F, 0x00, 0x0D, 0x09, 0x00]), Some(Reply::Error10(0x09)));
        assert_eq!(match_reply(&ask, &[0x11, 0x02, 0xFF, 0x00, 0x0D, 0x05, 0x00]), Some(Reply::Error20(0x05)));
        // Another slot, a notification (software id 0), a short or foreign report: not ours.
        assert_eq!(match_reply(&ask, &[0x11, 0x03, 0x00, 0x0D, 0x06, 0x00, 0x03]), None);
        assert_eq!(match_reply(&ask, &[0x11, 0x02, 0x00, 0x00, 0x06, 0x00, 0x03]), None);
        assert_eq!(match_reply(&ask, &[0x11, 0x02, 0x00, 0x0D]), None);
        assert_eq!(match_reply(&ask, &[0x20, 0x02, 0x00, 0x0D, 0x06, 0x00, 0x03]), None);
        assert_eq!(match_reply(&ask, &[]), None);
    }

    #[test]
    fn a_unified_reply_gives_a_percentage_or_a_rough_level() {
        assert_eq!(parse_unified(&[64, 0x04, 0x00, 0x00]).percent, Some(64));
        assert_eq!(parse_unified(&[64, 0x04, 0x00, 0x00]).charge_text, None);
        assert_eq!(parse_unified(&[64, 0x04, 0x01, 0x00]).charge_text.as_deref(), Some("charging"));
        assert_eq!(parse_unified(&[100, 0x08, 0x03, 0x00]).charge_text.as_deref(), Some("fully charged"));
        // No percentage: the rough level stands in.
        assert_eq!(parse_unified(&[0, 0x08, 0x00, 0x00]).level.as_deref(), Some("FULL"));
        assert_eq!(parse_unified(&[0, 0x04, 0x00, 0x00]).level.as_deref(), Some("MEDIUM"));
        assert_eq!(parse_unified(&[0, 0x02, 0x00, 0x00]).level.as_deref(), Some("LOW"));
        assert_eq!(parse_unified(&[0, 0x01, 0x00, 0x00]).level.as_deref(), Some("EMPTY"));
        assert_eq!(parse_unified(&[0, 0x02, 0x00, 0x00]).percent, None);
    }

    #[test]
    fn a_unified_reply_with_nothing_in_it_is_no_data() {
        let cases: [&[u8]; 5] = [&[0, 0, 0, 0], &[200, 0, 0, 0], &[101, 0xF0, 0, 0], &[64, 0x04], &[]];
        for bad in cases {
            let r = parse_unified(bad);
            assert_eq!((r.status, r.percent, r.level), (Status::NoData, None, None), "{bad:?}");
        }
    }

    #[test]
    fn a_status_reply_gives_a_percentage() {
        assert_eq!(parse_status(&[50, 30, 0x00]).percent, Some(50));
        assert_eq!(parse_status(&[100, 0, 0x03]).charge_text.as_deref(), Some("fully charged"));
        assert_eq!(parse_status(&[80, 0, 0x04]).charge_text.as_deref(), Some("charging"));
    }

    #[test]
    fn a_status_reply_out_of_range_is_no_data() {
        // Zero means "unknown" here, never 0%.
        let cases: [&[u8]; 4] = [&[0, 0, 0x00], &[101, 0, 0], &[255, 0, 0], &[50, 30]];
        for bad in cases {
            let r = parse_status(bad);
            assert_eq!((r.status, r.percent), (Status::NoData, None), "{bad:?}");
        }
    }

    #[test]
    fn a_voltage_reply_is_turned_into_an_estimate() {
        assert_eq!(parse_voltage(&[0x10, 0x68, 0x00]).percent, Some(100)); // 4.2 V
        let r = parse_voltage(&[0x0E, 0xD8, 0x00]); // 3.8 V
        assert_eq!((r.percent, r.detail.as_deref(), r.charge_text), (Some(50), Some("estimated from voltage"), None));
        assert_eq!(parse_voltage(&[0x0E, 0xD8, 0x80]).charge_text.as_deref(), Some("charging"));
        assert_eq!(parse_voltage(&[0x0E, 0xD8, 0x81]).charge_text.as_deref(), Some("fully charged"));
        assert_eq!(percent_from_millivolts(3400), 0);
    }

    #[test]
    fn a_voltage_out_of_range_is_no_data() {
        let cases: [&[u8]; 5] = [&[0x00, 0x05, 0x00], &[0xFF, 0xFF, 0x00], &[0x0B, 0xB7, 0x00], &[0x11, 0x95, 0x00], &[0x0E]];
        for bad in cases {
            let r = parse_voltage(bad);
            assert_eq!((r.status, r.percent), (Status::NoData, None), "{bad:?}");
        }
    }

    #[test]
    fn a_headset_reply_is_read_on_its_own_curve() {
        assert_eq!(parse_headset(&[0x11, 0xFF, 0x08, 0x0A, 0x0F, 0x0A, 0x01], CURVE_G633).and_then(|r| r.percent), Some(60)); // 3850 mV
        assert_eq!(parse_headset(&[0x11, 0xFF, 0x08, 0x0A, 0x0F, 0x0A, 0x03], CURVE_G633).and_then(|r| r.charge_text).as_deref(), Some("charging"));
        assert_eq!(interpolate(3900, CURVE_G633), 70);
        assert_eq!(interpolate(5000, CURVE_G633), 100);
        assert_eq!(interpolate(3000, CURVE_G633), 0);
        // Every curve stays inside 0 to 100, whatever the voltage.
        for curve in [CURVE_G533, CURVE_G535, CURVE_G633, CURVE_GPRO, CURVE] {
            assert!((2500..5000).all(|mv| (0..=100).contains(&interpolate(mv, curve))));
        }
    }

    #[test]
    fn a_headset_that_is_off_or_sends_garbage_is_no_data() {
        // The receiver answers FF or 8F in place of the index.
        assert_eq!(parse_headset(&[0x11, 0xFF, 0xFF, 0x08, 0x0A, 0x09, 0x00], CURVE_G633), None);
        assert_eq!(parse_headset(&[0x10, 0xFF, 0x8F, 0x08, 0x0A, 0x09, 0x00], CURVE_G633), None);
        // A voltage no cell has, and a reply cut short.
        assert_eq!(parse_headset(&[0x11, 0xFF, 0x08, 0x0A, 0x00, 0x00, 0x01], CURVE_G633), None);
        assert_eq!(parse_headset(&[0x11, 0xFF, 0x08, 0x0A, 0xFF, 0xFF, 0x01], CURVE_G633), None);
        assert_eq!(parse_headset(&[0x11, 0xFF, 0x08, 0x0A], CURVE_G633), None);
    }

    #[test]
    fn a_device_name_gets_the_brand_once() {
        assert_eq!(clean_name("G305").as_deref(), Some("Logitech G305"));
        assert_eq!(clean_name("Logitech G502").as_deref(), Some("Logitech G502"));
        assert_eq!(clean_name(" logitech MX ").as_deref(), Some("logitech MX"));
        assert_eq!(clean_name("   "), None);
    }

    #[test]
    fn receivers_and_headsets_are_handled_and_nothing_else() {
        let p = provider();
        assert_eq!(p.name(), "Logitech");
        assert!(p.handles(0x046D, 0x0A87) && p.handles(0x046D, 0xC52B) && p.handles(0x046D, 0xC548));
        assert!(!p.handles(0x046D, 0xC08B) && !p.handles(0x1532, 0xC52B));
        // No ID is listed twice.
        for (i, r) in RECEIVERS.iter().enumerate() {
            assert!(RECEIVERS[..i].iter().all(|o| o.0 != r.0), "{:04X}", r.0);
        }
        for (i, s) in HEADSETS.iter().enumerate() {
            assert!(HEADSETS[..i].iter().all(|o| o.pid != s.pid), "{:04X}", s.pid);
        }
    }
}
