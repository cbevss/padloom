// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/SwitchProProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// Report layout as in the Linux hid-nintendo driver, the layout only.

//! Nintendo Switch Pro Controller (057E:2009). Nothing is ever sent: it is read from one report
//! the controller already streams.
//!
//! Over Bluetooth the controller starts in a simple mode (report 0x3F) that carries no battery.
//! The full report 0x30 only starts once a program such as Steam asks the controller for it,
//! and Padloom's battery code never writes to it, so without such a program the reading is
//! "no data".
//!
//! The controller only gives five bands, so the reading is a rough level, never a made-up
//! percentage.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::time::Duration;

const VID: u16 = 0x057E;
const PID: u16 = 0x2009;

const GAMEPAD_USAGE_PAGE: u16 = 0x0001;
const GAMEPAD_USAGE: u16 = 0x0005;

const WAIT_FOR_REPORT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ProStatus {
    level: &'static str,
    charging: bool,
    critical: bool,
}

/// Report 0x30 (or the reply 0x21) of at least 13 bytes. Byte 2 holds the battery: bits 7 to 5
/// are the level 0 to 4 (empty, critical, low, medium, full), bit 4 is charging. The simple
/// report 0x3F, anything shorter and a level above 4 are no data.
fn parse_status(r: &[u8]) -> Option<ProStatus> {
    if r.len() < 13 || (r[0] != 0x30 && r[0] != 0x21) {
        return None;
    }
    let level = (r[2] & 0xE0) >> 5;
    let band = match level {
        4 => "FULL",
        3 => "MEDIUM",
        2 | 1 => "LOW",
        0 => "EMPTY",
        _ => return None,
    };
    Some(ProStatus { level: band, charging: r[2] & 0x10 != 0, critical: level == 1 })
}

/// `pads` is how many of these controllers are connected.
fn to_reading(status: ProStatus, pads: usize) -> Reading {
    let mut details: Vec<String> = Vec::new();
    if status.critical {
        details.push("critical".to_string());
    }
    if status.charging {
        details.push("charging".to_string());
    }
    if pads > 1 {
        details.push(format!("{pads} controllers; showing the first"));
    }
    Reading::coarse(status.level).detail(&details.join(", "))
}

struct SwitchPro;

impl Provider for SwitchPro {
    fn name(&self) -> &'static str {
        "Switch Pro Controller"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID)]
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "nintendo:switch-pro".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "Switch Pro Controller".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        let pads: Vec<&Collection> = ctx.find(VID, PID).filter(|c| c.usage_page == GAMEPAD_USAGE_PAGE && c.usage == GAMEPAD_USAGE && !hid::is_system_reserved(c.usage_page, c.usage)).collect();
        let Some(first) = pads.first().copied() else {
            return Reading::disconnected().detail("controller not present");
        };
        let report = hid::wait_for_report(first, |r| parse_status(r).is_some(), WAIT_FOR_REPORT);
        match report.as_deref().and_then(parse_status) {
            Some(status) => to_reading(status, pads.len()),
            None => Reading::no_data("the controller only reports battery while another app (like Steam) is open"),
        }
    }
}

pub fn provider() -> Box<dyn Provider> {
    Box::new(SwitchPro)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    /// A full report as it arrives over Bluetooth, with the battery byte set.
    fn full(battery: u8) -> Vec<u8> {
        let mut r = vec![0u8; 362];
        (r[0], r[1], r[2], r[12]) = (0x30, 0xA5, battery, 0x09);
        r
    }

    #[test]
    fn the_five_bands_become_rough_levels() {
        // A real report (Bluetooth, Steam open): 30 A5 40 is level 2, low, not charging.
        assert_eq!(parse_status(&full(0x40)), Some(ProStatus { level: "LOW", charging: false, critical: false }));
        assert_eq!(parse_status(&full(0x90)), Some(ProStatus { level: "FULL", charging: true, critical: false }));
        assert_eq!(parse_status(&full(0x60)).map(|s| s.level), Some("MEDIUM"));
        // Critical is shown as low, and marked.
        assert_eq!(parse_status(&full(0x20)), Some(ProStatus { level: "LOW", charging: false, critical: true }));
        assert_eq!(parse_status(&full(0x00)).map(|s| s.level), Some("EMPTY"));
        // The reply to a question some other program asked carries it too.
        let mut reply = vec![0u8; 49];
        (reply[0], reply[2]) = (0x21, 0x8E);
        assert_eq!(parse_status(&reply), Some(ProStatus { level: "FULL", charging: false, critical: false }));
    }

    #[test]
    fn a_report_without_a_battery_is_no_data() {
        assert_eq!(parse_status(&full(0xA0)), None, "level 5");
        assert_eq!(parse_status(&full(0xFF)), None, "level 7");
        // The simple mode's report has no battery, whatever is in byte 2.
        let mut simple = vec![0u8; 362];
        (simple[0], simple[2]) = (0x3F, 0x80);
        assert_eq!(parse_status(&simple), None);
        assert_eq!(parse_status(&[0x30, 0x00, 0x80]), None, "too short");
        assert_eq!(parse_status(&[]), None, "empty");
    }

    #[test]
    fn the_reading_is_a_level_and_never_a_percentage() {
        let r = to_reading(ProStatus { level: "LOW", charging: true, critical: true }, 2);
        assert_eq!((r.status, r.percent, r.level.as_deref()), (Status::Ok, None, Some("LOW")));
        assert_eq!(r.detail.as_deref(), Some("critical, charging, 2 controllers; showing the first"));
        assert_eq!(to_reading(ProStatus { level: "FULL", charging: false, critical: false }, 1).detail, None);
    }

    #[test]
    fn only_the_switch_pro_controller_is_claimed() {
        assert_eq!(provider().ids(), [(0x057E, 0x2009)]);
        assert_eq!(provider().logical_key(0x057E, 0x2009), "nintendo:switch-pro");
        let ctx = Ctx { all: &[], claimed: Vec::new() };
        assert_eq!(provider().read(&ctx).status, Status::Disconnected);
    }
}
