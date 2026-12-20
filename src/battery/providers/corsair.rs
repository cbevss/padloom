// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/CorsairProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
//
// Report formats only (no code copied), as credited upstream: HeadsetControl (GPL-3.0) for
// the headsets, OpenLinkHub (GPL-3.0) for Slipstream and the list of models.

//! Corsair (vendor 1B1C): mice and keyboards on the Slipstream dongle, the old Void headsets,
//! headsets on the new receivers (Void Wireless V2, HS80 Max, Virtuoso Max) and Virtuoso XT/SE.
//! One question at a time, and only questions that READ (GET): no software mode, nothing that
//! changes a setting.
//!
//! Corsair's newer protocol ("Bragi") asks for a property: 0x0F is the battery in tenths of a
//! percent (0..1000), 0x10 the charging state (1 = charging). The answer is
//! [source] [echo of the command] [status, 0 = ok] [value, little-endian].
//! Each family wraps it its own way:
//!   Slipstream  -> 00 <endpoint> 02 0F     (answer without a report ID)
//!   V2 receiver -> 00 02 09 02 0F          (after a "wake up" of the receiver and the headset)
//!   Virtuoso XT -> 02 <target 09|08> 02 0F (answer with report ID 01)
//! The old Void headsets use something else: C9 64, level in byte 2 and state in byte 4.

use crate::battery::hid::{self, Collection};
use crate::battery::{known, Entry, Kind, Origin, Reading, Standalone, Status};
use std::time::Duration;

const VID: u16 = 0x1B1C;
const ASK_TIMEOUT: Duration = Duration::from_millis(800);

const GET: u8 = 0x02;
const PROP_BATTERY: u8 = 0x0F;
const PROP_CHARGE: u8 = 0x10;

const NO_CHANNEL: &str = "couldn't find this device's battery channel";
const NOT_OPEN: &str = "the battery channel didn't open";
const HEADSET_OFF: &str = "headset off or far from the receiver; turn it on and refresh";

/// The reply ended before the byte the format needs.
#[derive(Debug, PartialEq)]
struct Short;

// Slipstream (OpenLinkHub, devices.go and slipstream/slipstream.go; product IDs in decimal,
// as they are written there).
const SLIPSTREAM_DONGLES: &[u16] = &[7132, 7039, 7078, 11008, 7013, 7041];

const PAIRED: &[(u16, &str, Kind)] = &[
    (7163, "Corsair M55 Wireless", Kind::Mouse),
    (7131, "Corsair Scimitar Elite Wireless", Kind::Mouse),
    (11042, "Corsair Scimitar Elite Wireless SE", Kind::Mouse),
    (7096, "Corsair Nightsabre Wireless", Kind::Mouse),
    (7083, "Corsair K100 Air Wireless", Kind::Keyboard),
    (6988, "Corsair Ironclaw RGB Wireless", Kind::Mouse),
    (11058, "Corsair Ironclaw SE Wireless", Kind::Mouse),
    (7038, "Corsair Dark Core RGB Pro SE", Kind::Mouse),
    (7040, "Corsair Dark Core RGB Pro", Kind::Mouse),
    (7153, "Corsair M75 Wireless", Kind::Mouse),
    (11016, "Corsair M75 Wireless", Kind::Mouse),
    (7154, "Corsair M75 Air Wireless", Kind::Mouse),
    (7006, "Corsair Harpoon RGB Wireless", Kind::Mouse),
    (11054, "Corsair Harpoon V2 Wireless", Kind::Mouse),
    (7090, "Corsair Darkstar RGB Wireless", Kind::Mouse),
    (7093, "Corsair M65 RGB Ultra Wireless", Kind::Mouse),
    (7126, "Corsair M65 RGB Ultra Wireless", Kind::Mouse),
    (11010, "Corsair K70 Core TKL Wireless", Kind::Keyboard),
    (7064, "Corsair Sabre RGB Pro Wireless", Kind::Mouse),
    (7094, "Corsair K70 Pro Mini Wireless", Kind::Keyboard),
    (11012, "Corsair Makr 75", Kind::Keyboard),
    (7022, "Corsair K57 RGB Wireless", Kind::Keyboard),
];

// The new headset receivers (HeadsetControl corsair_void_v2w; the interfaces of the extra
// ones from OpenLinkHub): product ID, name, interface.
const V2_RECEIVERS: &[(u16, &str, u8)] = &[
    (0x2A08, "Corsair Void Wireless V2", 4),
    (0x2A02, "Corsair Virtuoso Max Wireless", 4),
    (0x2A03, "Corsair Virtuoso Max Wireless", 4),
    (0x0A97, "Corsair HS80 Max Wireless", 4),
    (0x2A0F, "Corsair HS80 Max Wireless", 4),
    (0x2A0C, "Corsair HS80 Max Wireless", 3),
    (0x2A05, "Corsair Void Max Wireless V2", 3),
    (0x2A12, "Corsair Void Max Wireless V2", 3),
];

// Virtuoso XT/SE (HeadsetControl corsair_virtuoso_xt): product ID, name, on its cable.
const VIRTUOSO: &[(u16, &str, bool)] = &[
    (0x0A64, "Corsair Virtuoso XT", false),
    (0x0A62, "Corsair Virtuoso XT", true),
    (0x0A3E, "Corsair Virtuoso SE", false),
    (0x0A3D, "Corsair Virtuoso SE", true),
];

// The old Void headsets (HeadsetControl corsair_void_rich).
const VOID_CLASSIC: &[u16] = &[
    0x1B1C, 0x1B27, 0x0A14, 0x0A16, 0x0A17, 0x0A1D, 0x0A1A, 0x1B2A, 0x1B23, 0x1B29, 0x0A55, 0x0A51, 0x0A52, 0x0A38, 0x0A4F, 0x0A2B, 0x0A75, 0x0A56,
];

pub fn provider() -> Box<dyn Standalone> {
    Box::new(Corsair)
}

struct Corsair;

impl Standalone for Corsair {
    fn name(&self) -> &'static str {
        "Corsair"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        vid == VID && (SLIPSTREAM_DONGLES.contains(&pid) || V2_RECEIVERS.iter().any(|r| r.0 == pid) || VIRTUOSO.iter().any(|v| v.0 == pid) || VOID_CLASSIC.contains(&pid))
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        let mut pids: Vec<u16> = Vec::new();
        for c in all {
            if self.handles(c.vid, c.pid) && !pids.contains(&c.pid) {
                pids.push(c.pid);
            }
        }
        let mut found = Vec::new();
        for pid in pids {
            let cols: Vec<&Collection> = all.iter().filter(|c| c.vid == VID && c.pid == pid).collect();
            let key = format!("corsair:{pid:04X}");
            if SLIPSTREAM_DONGLES.contains(&pid) {
                match read_slipstream(pid, &cols) {
                    Ok(entries) => found.extend(entries),
                    Err(Short) => found.push(entry(&key, &format!("Corsair ({pid:04X})"), pid, Kind::Generic, false, Reading::no_data("reply too short"))),
                }
            } else if let Some(&(_, name, interface)) = V2_RECEIVERS.iter().find(|r| r.0 == pid) {
                found.push(entry(&key, name, pid, Kind::Headset, false, read_v2(&cols, interface)));
            } else if let Some(&(_, name, wired)) = VIRTUOSO.iter().find(|v| v.0 == pid) {
                found.push(entry(&key, name, pid, Kind::Headset, wired, read_virtuoso(&cols, wired)));
            } else {
                found.push(entry(&key, "Corsair Void", pid, Kind::Headset, false, read_void(&cols)));
            }
        }
        found
    }
}

/// The collection of one interface that takes a question and answers. Page 0 accepts any.
fn pick<'a>(cols: &[&'a Collection], interface: u8, page: u16) -> Option<&'a Collection> {
    let mi = format!("&mi_{interface:02}");
    cols.iter().copied().find(|c| hid::can_ask(c) && c.output_len > 0 && c.input_len > 0 && (page == 0 || c.usage_page == page) && c.path.to_ascii_lowercase().contains(&mi))
}

fn entry(key: &str, name: &str, pid: u16, kind: Kind, wired: bool, reading: Reading) -> Entry {
    let mut e = Entry::new(key, name, reading);
    e.hardware_id = known::id(VID, pid);
    e.provider = "Corsair";
    e.kind = kind;
    e.origin = if wired { Origin::Cable } else { Origin::Dongle };
    e
}

fn at(d: &[u8], i: usize) -> Result<u8, Short> {
    d.get(i).copied().ok_or(Short)
}

// ---- Slipstream ----

fn read_slipstream(dongle: u16, cols: &[&Collection]) -> Result<Vec<Entry>, Short> {
    let key = format!("corsair:{dongle:04X}");
    let receiver = |reading: Reading| entry(&key, "Corsair Slipstream receiver", dongle, Kind::Generic, false, reading);
    let Some(target) = pick(cols, 1, 0) else {
        return Ok(vec![receiver(Reading::no_data(NOT_OPEN))]);
    };
    let Some(mut request) = hid::Request::open(&[target]) else {
        return Ok(vec![receiver(Reading::no_data(NOT_OPEN))]);
    };
    // The answer comes back without its report ID byte.
    let mut send = |payload: &[u8]| -> Option<Vec<u8>> {
        let mut question = vec![0x00];
        question.extend_from_slice(payload);
        let echo = payload[1];
        let reply = request.ask(target, &question, &|r: &[u8]| r.len() > 4 && r[0] == 0x00 && r[2] == echo, ASK_TIMEOUT)?;
        Some(reply[1..].to_vec())
    };

    // The receiver's list (its "file" 0x24): open, read, close. These read the receiver itself.
    send(&[0x08, 0x05, 0x01, 0x24]);
    send(&[0x08, 0x0D, 0x00, 0x24]);
    send(&[0x08, 0x09, 0x00, 0x24]);
    let list = send(&[0x08, 0x08, 0x00, 0x24]);
    send(&[0x08, 0x05, 0x01]);

    let mut paired = match list {
        Some(list) => parse_paired_list(&list)?,
        None => Vec::new(),
    };
    if paired.is_empty() {
        // No list: try the endpoint a single device would be on.
        paired.push((0, 0x09));
    }

    let mut result = Vec::new();
    for (pid, endpoint) in paired {
        let (name, kind) = PAIRED.iter().find(|p| p.0 == pid).map_or(("Corsair (wireless)", Kind::Generic), |p| (p.1, p.2));
        let reading = match send(&[endpoint, GET, PROP_BATTERY]) {
            Some(battery) => parse_bragi(&battery, 2, 3, false)?,
            None => None,
        };
        // Nothing back: the device is off or asleep, and gets no row.
        if let Some(reading) = reading {
            result.push(entry(&format!("corsair:{dongle:04X}:{pid}"), name, dongle, kind, false, reading));
        }
    }
    if result.is_empty() {
        result.push(receiver(Reading::no_data("no device answered; turn the device on and refresh")));
    }
    Ok(result)
}

/// The receiver's list (without the report ID): byte 5 is how many, then for each device
/// vid(2) ?(2) pid(2, little-endian) type idLen id. The endpoint is 08 + type, or 09 if there
/// is only one device.
fn parse_paired_list(d: &[u8]) -> Result<Vec<(u16, u8)>, Short> {
    let count = at(d, 5)? as usize;
    let mut list = Vec::new();
    let mut pos = 6;
    for _ in 0..count {
        if pos + 8 > d.len() {
            break;
        }
        let pid = d[pos + 4] as u16 | (d[pos + 5] as u16) << 8;
        let kind = d[pos + 6];
        let id_len = d[pos + 7] as usize;
        list.push((pid, if count == 1 { 0x09 } else { 0x08u8.wrapping_add(kind) }));
        pos += 8 + id_len;
    }
    Ok(list)
}

/// A Bragi answer: status ok and a value of 1..1000 (tenths of a percent). `None` is no device.
fn parse_bragi(d: &[u8], status_at: usize, value_at: usize, charging: bool) -> Result<Option<Reading>, Short> {
    if at(d, status_at)? != 0x00 {
        return Ok(None);
    }
    let tenths = at(d, value_at)? as i32 | (at(d, value_at + 1)? as i32) << 8;
    if tenths == 0 || tenths > 1000 {
        return Ok(None);
    }
    let r = Reading::percentage(tenths / 10);
    Ok(Some(if charging && r.status == Status::Ok { r.charge("charging") } else { r }))
}

// ---- The V2 receivers ----

fn read_v2(cols: &[&Collection], interface: u8) -> Reading {
    let Some(target) = pick(cols, interface, 0) else {
        return Reading::no_data(NO_CHANNEL);
    };
    let Some(mut request) = hid::Request::open(&[target]) else {
        return Reading::no_data(NOT_OPEN);
    };
    let mut send = |endpoint: u8, prop: u8| -> Option<Vec<u8>> {
        let reply = request.ask(target, &[0x00, 0x02, endpoint, GET, prop], &|r: &[u8]| r.len() > 6, ASK_TIMEOUT)?;
        Some(reply[1..].to_vec())
    };

    // A "wake up" without software mode: the receiver's firmware and heartbeat are read, then
    // the headset's heartbeat.
    send(0x08, 0x13);
    send(0x08, 0x12);
    if send(0x09, 0x12).is_none() {
        return Reading::no_data(HEADSET_OFF);
    }
    send(0x09, PROP_BATTERY).and_then(|battery| parse_v2(&battery)).unwrap_or_else(|| Reading::no_data("the headset didn't report its battery"))
}

/// Without the report ID: level in bytes 4 and 5, tenths of a percent.
fn parse_v2(d: &[u8]) -> Option<Reading> {
    let tenths = *d.get(4)? as i32 | (*d.get(5)? as i32) << 8;
    (tenths != 0 && tenths <= 1000).then(|| Reading::percentage(tenths / 10))
}

// ---- Virtuoso XT/SE ----

fn read_virtuoso(cols: &[&Collection], wired: bool) -> Reading {
    let Some(target) = pick(cols, 3, 0xFF42) else {
        return Reading::no_data(NO_CHANNEL);
    };
    let Some(mut request) = hid::Request::open(&[target]) else {
        return Reading::no_data(NOT_OPEN);
    };
    let mut send = |to: u8, prop: u8| -> Option<Vec<u8>> {
        let from: u8 = if to == 0x08 { 0x00 } else { 0x01 };
        request.ask(target, &[0x02, to, GET, prop], &|r: &[u8]| r.len() > 7 && r[0] == 0x01 && r[1] == from && r[2] == GET, ASK_TIMEOUT)
    };

    // Only the XT on its cable answers for itself (08); the rest answer through the headset (09).
    let order: [u8; 2] = if wired { [0x08, 0x09] } else { [0x09, 0x08] };
    for to in order {
        let Some(battery) = send(to, PROP_BATTERY) else { continue };
        if battery[3] != 0x00 {
            continue;
        }
        let charging = send(to, PROP_CHARGE).is_some_and(|c| c[3] == 0x00 && c[4] == 0x01);
        // The answer is longer than 7 bytes, so it can't be too short here.
        if let Ok(Some(reading)) = parse_bragi(&battery, 3, 4, charging) {
            return reading;
        }
    }
    Reading::no_data(HEADSET_OFF)
}

// ---- The old Void headsets ----

fn read_void(cols: &[&Collection]) -> Reading {
    let Some(target) = pick(cols, 3, 0xFFC5) else {
        return Reading::no_data(NO_CHANNEL);
    };
    let Some(mut request) = hid::Request::open(&[target]) else {
        return Reading::no_data(NOT_OPEN);
    };
    let Some(reply) = request.ask(target, &[0xC9, 0x64], &|r: &[u8]| r.len() >= 5, ASK_TIMEOUT) else {
        return Reading::no_data("didn't answer; turn the headset on and refresh");
    };
    parse_void(&reply).unwrap_or_else(|| Reading::no_data(HEADSET_OFF))
}

/// Byte 2 is the level (bit 7 = microphone raised), byte 4 the state: 0 no headset, 1 or 2
/// normal or low, 4 or 5 charging. `None` is no headset.
fn parse_void(r: &[u8]) -> Option<Reading> {
    let (Some(&raw), Some(&status)) = (r.get(2), r.get(4)) else {
        return Some(Reading::no_data("reply too short"));
    };
    if !matches!(status, 1 | 2 | 4 | 5) {
        return None;
    }
    let level = raw & 0x7F;
    if level > 100 {
        // A value that makes no sense never becomes 100%.
        return Some(Reading::no_data("the device sent an out-of-range value"));
    }
    let r = Reading::percentage(level as i32);
    Some(if matches!(status, 4 | 5) { r.charge("charging") } else { r })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(r: Result<Option<Reading>, Short>) -> Option<u8> {
        r.unwrap().and_then(|r| r.percent)
    }

    #[test]
    fn the_slipstream_list_gives_each_device_its_endpoint() {
        // One device: vendor 1B1C, product 7040 (Dark Core RGB Pro), type 1, a 2-byte ID.
        let one: [u8; 16] = [0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x1C, 0x1B, 0x00, 0x00, 0x80, 0x1B, 0x01, 0x02, 0x41, 0x42];
        assert_eq!(parse_paired_list(&one), Ok(vec![(7040, 0x09)]));
        // Two devices: the endpoint is 08 + type.
        let two: [u8; 22] = [0x00, 0x08, 0x00, 0x00, 0x00, 0x02, 0x1C, 0x1B, 0, 0, 0x80, 0x1B, 0x01, 0x00, 0x1C, 0x1B, 0, 0, 0xAB, 0x1B, 0x02, 0x00];
        assert_eq!(parse_paired_list(&two), Ok(vec![(7040, 0x09), (7083, 0x0A)]));
        // A list cut off mid-device keeps only the whole ones; one with no count is too short.
        assert_eq!(parse_paired_list(&two[..18]), Ok(vec![(7040, 0x09)]));
        assert_eq!(parse_paired_list(&[0x00, 0x08, 0x00, 0x00, 0x00, 0x00]), Ok(vec![]));
        assert_eq!(parse_paired_list(&[0x00, 0x08, 0x00]), Err(Short));
        // A count far beyond the data doesn't read past the end.
        assert_eq!(parse_paired_list(&[0, 0, 0, 0, 0, 0xFF, 1, 2, 3]), Ok(vec![]));
    }

    #[test]
    fn a_bragi_answer_is_tenths_of_a_percent() {
        assert_eq!(percent(parse_bragi(&[0x09, 0x02, 0x00, 0x4D, 0x03], 2, 3, false)), Some(84));
        assert_eq!(percent(parse_bragi(&[0x09, 0x02, 0x00, 0xE8, 0x03], 2, 3, false)), Some(100));
        let charging = parse_bragi(&[0x01, 0x01, 0x02, 0x00, 0x4D, 0x03], 3, 4, true).unwrap().unwrap();
        assert_eq!((charging.percent, charging.charge_text.as_deref()), (Some(84), Some("charging")));
        assert_eq!(parse_v2(&[0x02, 0x09, 0x02, 0x00, 0x62, 0x02]).and_then(|r| r.percent), Some(61));
    }

    #[test]
    fn a_bad_bragi_answer_is_no_device_never_a_number() {
        // A bad status, zero, and anything above 1000.
        assert_eq!(parse_bragi(&[0x09, 0x02, 0x05, 0x4D, 0x03], 2, 3, false), Ok(None));
        assert_eq!(parse_bragi(&[0x09, 0x02, 0x00, 0x00, 0x00], 2, 3, false), Ok(None));
        assert_eq!(parse_bragi(&[0x09, 0x02, 0x00, 0xE9, 0x03], 2, 3, false), Ok(None));
        assert_eq!(parse_bragi(&[0x09, 0x02, 0x00, 0xFF, 0xFF], 2, 3, true), Ok(None));
        assert_eq!(parse_bragi(&[0x09, 0x02, 0x00, 0x4D], 2, 3, false), Err(Short));
        assert_eq!(parse_bragi(&[], 2, 3, false), Err(Short));
        assert!(parse_v2(&[0x02, 0x09, 0x02, 0x00, 0x00, 0x00]).is_none());
        assert!(parse_v2(&[0x02, 0x09, 0x02, 0x00, 0xFF, 0xFF]).is_none());
        assert!(parse_v2(&[0x02, 0x09, 0x02, 0x00, 0x62]).is_none());
    }

    #[test]
    fn an_old_void_gives_its_level_without_the_microphone_bit() {
        assert_eq!(parse_void(&[0x64, 0x00, 0x80 | 55, 0x00, 0x01]).and_then(|r| r.percent), Some(55));
        assert_eq!(parse_void(&[0x64, 0x00, 55, 0x00, 0x05]).and_then(|r| r.charge_text).as_deref(), Some("charging"));
        assert_eq!(parse_void(&[0x64, 0x00, 55, 0x00, 0x02]).and_then(|r| r.charge_text), None);
        // State 0 (and anything unknown) is no headset.
        assert!(parse_void(&[0x64, 0x00, 55, 0x00, 0x00]).is_none());
        assert!(parse_void(&[0x64, 0x00, 55, 0x00, 0x03]).is_none());
        // Out of range, or too short: no data, not 100%, and not charging.
        for bad in [parse_void(&[0x64, 0x00, 0x7F, 0x00, 0x04]), parse_void(&[0x64, 0x00, 55])] {
            let r = bad.unwrap();
            assert_eq!((r.status, r.percent, r.charge_text), (Status::NoData, None, None));
        }
    }

    #[test]
    fn only_known_corsair_devices_are_handled() {
        let p = provider();
        assert!(p.handles(0x1B1C, 7132) && p.handles(0x1B1C, 0x0A64) && p.handles(0x1B1C, 0x2A0C) && p.handles(0x1B1C, 0x0A14));
        assert!(!p.handles(0x1B1C, 0x0001) && !p.handles(0x1B1D, 7132));
        // A paired device's own ID is not something to open: only its dongle is.
        assert!(!p.handles(0x1B1C, 7040));
        // No product ID belongs to two families.
        let mut seen = std::collections::HashSet::new();
        let ids = SLIPSTREAM_DONGLES.iter().chain(VOID_CLASSIC).copied().chain(V2_RECEIVERS.iter().map(|r| r.0)).chain(VIRTUOSO.iter().map(|v| v.0));
        for pid in ids {
            assert!(seen.insert(pid), "{pid:04X} is listed twice");
        }
    }

    #[test]
    fn nothing_connected_gives_no_devices() {
        assert!(provider().discover(&[]).is_empty());
    }

    #[test]
    fn a_dongle_with_no_battery_channel_is_listed_with_no_data() {
        // No interface 1 to ask: one row for the receiver, nothing sent.
        let dongle = Collection { path: "hid#vid_1b1c&pid_1bdc&mi_00".into(), vid: 0x1B1C, pid: 7132, usage_page: 0xFF42, usage: 1, input_len: 64, output_len: 64, ..Default::default() };
        let sent = hid::sent();
        let found = provider().discover(&[dongle]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key.as_str(), found[0].reading.status, found[0].kind, found[0].origin), ("corsair:1BDC", Status::NoData, Kind::Generic, Origin::Dongle));
        assert_eq!(hid::sent(), sent);
    }
}
