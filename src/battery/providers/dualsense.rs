// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/DualSenseProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// Report layouts as in the Linux hid-playstation driver (GPL-2.0, Sony), the layout and the
// sums only. The DualShock 4 scale without a cable is the one DS4Windows uses (GPL-3.0), the
// sum only.

//! DualSense (PS5) and DualShock 4 (PS4). Nothing is ever sent: both are read from one report
//! the controller already streams.
//!
//! Over Bluetooth a PlayStation controller starts in a basic mode whose reports carry no
//! battery. The full reports only start once some program writes to it, and Padloom's battery
//! code never does, so the battery shows over Bluetooth only while another program (Steam, for
//! one) has already switched the controller over. Without that the reading is "no data".
//!
//! The report is read once and the device closed again: the controller sends about 250 reports
//! a second, so the value arrives in milliseconds and there is nothing to gain from listening.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::time::Duration;

const VID: u16 = 0x054C;
const DUALSENSE: u16 = 0x0CE6;
/// First and second version. The wireless adapter (054C:0BA0) is left out, as in Joule.
const DUALSHOCK4: [u16; 2] = [0x05C4, 0x09CC];

const GAMEPAD_USAGE_PAGE: u16 = 0x0001;
const GAMEPAD_USAGE: u16 = 0x0005;

const USB_LEN: usize = 64;
const BT_LEN: usize = 78;

const WAIT_FOR_REPORT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Charge {
    Discharging,
    Charging,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct PadStatus {
    percent: u8,
    charge: Charge,
}

/// DualSense: report 0x01 of 64 bytes (cable, status in byte 53) or report 0x31 of 78 bytes
/// (Bluetooth in full mode, byte 54). Low nibble is the level 0 to 10, high nibble the state:
/// 0 discharging, 1 charging, 2 full.
///
/// The length is checked with the ID because the basic Bluetooth report is also 0x01: without
/// it, its empty byte 53 would be read as 5% on a full controller. States above 2 (the firmware
/// uses 0xA, 0xB and 0xF for abnormal voltage and temperature) are dropped, not shown.
fn parse_dualsense(r: &[u8]) -> Option<PadStatus> {
    let at = if r.len() == USB_LEN && r[0] == 0x01 {
        53
    } else if r.len() == BT_LEN && r[0] == 0x31 {
        54
    } else {
        return None;
    };
    let (level, state) = (r[at] & 0x0F, r[at] >> 4);
    if level > 10 {
        return None;
    }
    let charge = match state {
        0 => Charge::Discharging,
        1 => Charge::Charging,
        2 => Charge::Full,
        _ => return None,
    };
    let percent = if charge == Charge::Full { 100 } else { (level * 10 + 5).min(100) };
    Some(PadStatus { percent, charge })
}

/// DualShock 4: report 0x01 of 64 bytes (cable, status in byte 30) or report 0x11 (Bluetooth in
/// full mode, byte 32; Windows hands it over at the collection's size, 547 bytes). Low nibble
/// is the level, bit 0x10 says it is on the cable.
fn parse_dualshock4(r: &[u8]) -> Option<PadStatus> {
    let at = if r.len() == 64 && r[0] == 0x01 {
        30
    } else if r.len() >= 78 && r[0] == 0x11 {
        32
    } else {
        return None;
    };
    let level = r[at] & 0x0F;
    let cable = r[at] & 0x10 != 0;
    if cable {
        // On the cable: 0 to 9 is charging, 10 is 100% and still charging, 11 is fully
        // charged. 14 and 15 are charging errors: no data.
        return match level {
            0..=9 => Some(PadStatus { percent: level * 10 + 5, charge: Charge::Charging }),
            10 => Some(PadStatus { percent: 100, charge: Charge::Charging }),
            11 => Some(PadStatus { percent: 100, charge: Charge::Full }),
            _ => None,
        };
    }
    // Off the cable a full controller stops at level 8, so 8 is 100%.
    if level > 10 {
        return None;
    }
    Some(PadStatus { percent: (level as u32 * 100 / 8).min(100) as u8, charge: Charge::Discharging })
}

/// `pads` is how many controllers of this kind are connected.
fn to_reading(status: PadStatus, pads: usize) -> Reading {
    let mut reading = Reading::percentage(status.percent as i32);
    // Two controllers with the same IDs share one row: better to say which one was read.
    if pads > 1 {
        reading = reading.detail(&format!("{pads} controllers; showing the first"));
    }
    match status.charge {
        Charge::Charging => reading.charge("charging"),
        Charge::Full => reading.charge("fully charged"),
        Charge::Discharging => reading,
    }
}

/// Shared by both controllers: prefers the cable's collection (64 bytes) over the Bluetooth
/// one, and takes the first report the parser accepts within two seconds.
fn read_pad(ctx: &Ctx, pids: &[u16], parse: fn(&[u8]) -> Option<PadStatus>) -> Reading {
    let mut pads: Vec<&Collection> = Vec::new();
    for pid in pids {
        pads.extend(ctx.find(VID, *pid).filter(|c| c.usage_page == GAMEPAD_USAGE_PAGE && c.usage == GAMEPAD_USAGE && !hid::is_system_reserved(c.usage_page, c.usage)));
    }
    // A stable sort: among equals, the order they were found in stays.
    pads.sort_by_key(|c| c.input_len != USB_LEN);
    let Some(first) = pads.first().copied() else {
        return Reading::disconnected().detail("controller not present");
    };
    let report = hid::wait_for_report(first, move |r| parse(r).is_some(), WAIT_FOR_REPORT);
    match report.as_deref().and_then(parse) {
        Some(status) => to_reading(status, pads.len()),
        None if first.input_len == USB_LEN => Reading::no_data("no valid report in 2 s"),
        None => Reading::no_data("over Bluetooth the controller only reports battery while another app (like Steam) is open; plug in the cable"),
    }
}

struct DualSense;

impl Provider for DualSense {
    fn name(&self) -> &'static str {
        "DualSense"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, DUALSENSE)]
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "dualsense:ps5".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "DualSense (PS5)".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        read_pad(ctx, &[DUALSENSE], parse_dualsense)
    }
}

struct DualShock4;

impl Provider for DualShock4 {
    fn name(&self) -> &'static str {
        "DualShock 4"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        DUALSHOCK4.iter().map(|pid| (VID, *pid)).collect()
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "dualshock4:ps4".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "DualShock 4 (PS4)".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        read_pad(ctx, &DUALSHOCK4, parse_dualshock4)
    }
}

pub fn dualsense() -> Box<dyn Provider> {
    Box::new(DualSense)
}

pub fn dualshock4() -> Box<dyn Provider> {
    Box::new(DualShock4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    fn hex(spaced: &str) -> Vec<u8> {
        spaced.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A DualSense cable report: 64 bytes, status in byte 53.
    fn ds(status: u8) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[0] = 0x01;
        r[53] = status;
        r
    }

    fn with_id(mut report: Vec<u8>, id: u8) -> Vec<u8> {
        report[0] = id;
        report
    }

    fn percent(s: Option<PadStatus>) -> Option<u8> {
        s.map(|s| s.percent)
    }

    #[test]
    fn a_dualsense_on_its_cable_gives_level_and_charge_state() {
        // The controller measured for Joule: 0x29 is state 2 (full), level 9.
        assert_eq!(parse_dualsense(&ds(0x29)), Some(PadStatus { percent: 100, charge: Charge::Full }));
        assert_eq!(parse_dualsense(&ds(0x19)), Some(PadStatus { percent: 95, charge: Charge::Charging }));
        assert_eq!(parse_dualsense(&ds(0x09)), Some(PadStatus { percent: 95, charge: Charge::Discharging }));
        assert_eq!(percent(parse_dualsense(&ds(0x00))), Some(5));
        // Level 10 does not go past 100.
        assert_eq!(percent(parse_dualsense(&ds(0x0A))), Some(100));
    }

    #[test]
    fn a_dualsense_report_that_makes_no_sense_is_no_data() {
        assert_eq!(parse_dualsense(&ds(0x0B)), None, "level 11");
        assert_eq!(parse_dualsense(&ds(0xA5)), None, "abnormal state");
        assert_eq!(parse_dualsense(&ds(0x3F)), None, "state 3 and level 15");
        assert_eq!(parse_dualsense(&with_id(ds(0x29), 0x31)), None, "wrong report ID");
        assert_eq!(parse_dualsense(&[0x01, 0x00]), None, "too short");
        assert_eq!(parse_dualsense(&[]), None, "empty");
        // The basic Bluetooth report: 78 bytes with byte 53 empty. Without the length check
        // this would be shown as 5%.
        assert_eq!(parse_dualsense(&with_id(vec![0u8; 78], 0x01)), None);
    }

    #[test]
    fn a_dualsense_over_bluetooth_is_read_from_the_full_report() {
        // A real report from a Joule submission: byte 54 is 0x09.
        let bt = hex("31 61 7F 7E 7F 7B 00 00 01 08 00 00 00 55 C2 64 1B 06 00 04 00 00 00 5E 02 15 1F 3E FF C4 D5 A6 4B 0E 84 C0 42 21 85 DF 96 1B 84 09 09 00 00 00 00 00 8D E1 A6 4B 09 00 00 79 81 C9 0E E0 52 59 A3 00 00 00 00 00 00 00 00 00 D6 15 94 3E");
        assert_eq!(bt.len(), 78);
        assert_eq!(parse_dualsense(&bt), Some(PadStatus { percent: 95, charge: Charge::Discharging }));
        assert_eq!(parse_dualsense(&bt[..64]), None, "a cut-off 0x31");
    }

    #[test]
    fn a_dualshock_4_on_its_cable_follows_the_linux_scale() {
        // A real cable report from a Joule submission: byte 30 is 0x18.
        let usb = hex("01 7F 7C 7F 81 08 00 D4 00 00 EA C6 14 06 00 07 00 0A 00 16 00 23 21 FC 06 00 00 00 00 00 18 00 00 01 FA 81 32 17 00 80 00 00 00 00 80 00 00 00 80 00 00 00 00 80 00 00 00 80 00 00 00 00 80 00");
        assert_eq!(usb.len(), 64);
        assert_eq!(parse_dualshock4(&usb), Some(PadStatus { percent: 85, charge: Charge::Charging }));
        let mut r = usb.clone();
        r[30] = 0x1A;
        assert_eq!(parse_dualshock4(&r), Some(PadStatus { percent: 100, charge: Charge::Charging }));
        r[30] = 0x1B;
        assert_eq!(parse_dualshock4(&r), Some(PadStatus { percent: 100, charge: Charge::Full }));
        // A charging error, and a level that doesn't exist off the cable.
        r[30] = 0x1E;
        assert_eq!(parse_dualshock4(&r), None);
        r[30] = 0x0B;
        assert_eq!(parse_dualshock4(&r), None);
    }

    #[test]
    fn a_dualshock_4_over_bluetooth_is_full_at_level_8() {
        // A real Bluetooth report from a Joule submission: byte 32 is 0x08.
        let mut bt = vec![0u8; 547];
        let head = hex("11 C0 00 7F 7C 7F 81 08 00 60 00 00 AF 54 12 EB FC CF 00 C1 03 BF 03 37 16 0C F1 00 00 00 00 00 08");
        bt[..head.len()].copy_from_slice(&head);
        assert_eq!(parse_dualshock4(&bt), Some(PadStatus { percent: 100, charge: Charge::Discharging }));
        bt[32] = 0x04;
        assert_eq!(percent(parse_dualshock4(&bt)), Some(50));
        bt[32] = 0x00;
        assert_eq!(percent(parse_dualshock4(&bt)), Some(0));
        bt[32] = 0x0F;
        assert_eq!(parse_dualshock4(&bt), None);
        // The basic Bluetooth report has no battery in it.
        assert_eq!(parse_dualshock4(&with_id(vec![0u8; 547], 0x01)), None);
        assert_eq!(parse_dualshock4(&[0x11, 0x00]), None, "too short");
        assert_eq!(parse_dualshock4(&[]), None, "empty");
    }

    #[test]
    fn the_reading_says_how_the_controller_is_charging() {
        let r = to_reading(PadStatus { percent: 45, charge: Charge::Charging }, 1);
        assert_eq!((r.status, r.percent, r.charge_text.as_deref(), r.detail.as_deref()), (Status::Ok, Some(45), Some("charging"), None));
        let r = to_reading(PadStatus { percent: 100, charge: Charge::Full }, 2);
        assert_eq!(r.charge_text.as_deref(), Some("fully charged"));
        assert_eq!(r.detail.as_deref(), Some("2 controllers; showing the first"));
        assert_eq!(to_reading(PadStatus { percent: 60, charge: Charge::Discharging }, 1).charge_text, None);
    }

    #[test]
    fn each_provider_claims_only_its_own_controllers() {
        assert_eq!(dualsense().ids(), [(0x054C, 0x0CE6)]);
        assert_eq!(dualshock4().ids(), [(0x054C, 0x05C4), (0x054C, 0x09CC)]);
        assert_eq!((dualsense().logical_key(0, 0), dualshock4().logical_key(0, 0)), ("dualsense:ps5".to_string(), "dualshock4:ps4".to_string()));
        // With nothing connected there is nothing to read.
        let ctx = Ctx { all: &[], claimed: Vec::new() };
        assert_eq!(dualsense().read(&ctx).status, Status::Disconnected);
        assert_eq!(dualshock4().read(&ctx).status, Status::Disconnected);
    }
}
