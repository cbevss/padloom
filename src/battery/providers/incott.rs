// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/IncottProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// The report format comes from OpenMouse (AGPL-3.0,
// https://github.com/OpenMouse-Project/mouse-protocol, src/incott/index.ts).

//! Incott mice (8K receiver 093A:522C, cable 093A:622C). Listening only: nothing is asked.
//! While in use the mouse sends report 0x09 by itself on vendor collection 0xFF05:
//! `09 <battery> <dpi/polling> ...`. A battery of 100 or less is the percentage; above 100 it
//! is charging, and the percentage is the battery minus 128.
//!
//! OpenMouse checked this over a whole charge (09 5F = 95%, 09 E1 = charging at 97%). The
//! 0x8E question the maker's app uses gives back a frozen value, so it isn't used. As with
//! Attack Shark, the collection stays open and a reading waits up to 3 seconds for a report.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::time::Duration;

const VID: u16 = 0x093A;
const PID_DONGLE: u16 = 0x522C;
const PID_CABLE: u16 = 0x622C;
const VENDOR_PAGE: u16 = 0xFF05;
const REPORT_ID: u8 = 0x09;
const WAIT_FOR_REPORT: Duration = Duration::from_secs(3);
/// A value this young is used as it is, without waiting for another.
const RECENT: Duration = Duration::from_secs(10);

fn is_battery_collection(c: &Collection) -> bool {
    c.vid == VID && (c.pid == PID_DONGLE || c.pid == PID_CABLE) && c.usage_page == VENDOR_PAGE
}

/// A report with its ID in byte 0: `09 <battery> ...`. Gives the percentage and whether it is
/// charging.
pub(crate) fn parse(r: &[u8]) -> Option<(u8, bool)> {
    if r.len() < 3 || r[0] != REPORT_ID {
        return None;
    }
    let charging = r[1] > 100;
    let percent = if charging { r[1] as i32 - 128 } else { r[1] as i32 };
    (0..=100).contains(&percent).then_some((percent as u8, charging))
}

fn parse_percent(r: &[u8]) -> Option<u8> {
    parse(r).map(|p| p.0)
}

struct Incott {
    listener: hid::Listener,
}

pub fn provider() -> Box<dyn Provider> {
    Box::new(Incott { listener: hid::Listener::new("Incott", is_battery_collection, parse_percent, 1) })
}

impl Provider for Incott {
    fn name(&self) -> &'static str {
        "Incott"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID_DONGLE), (VID, PID_CABLE)]
    }

    /// The receiver and the cable are the same mouse: one row.
    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "incott:8k".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "Incott mouse".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        let cable = ctx.is_present(VID, PID_CABLE);
        let idle = || if cable { Reading::charging().detail("wired") } else { Reading::no_data("an idle mouse doesn't transmit; move it and refresh") };
        if !ctx.find(VID, if cable { PID_CABLE } else { PID_DONGLE }).any(|c| c.usage_page == VENDOR_PAGE) {
            return if cable { Reading::charging().detail("wired") } else { Reading::disconnected().detail("collection 0xFF05 not found") };
        }
        self.listener.ensure(ctx.all);
        if !self.listener.is_listening() {
            return Reading::no_data("couldn't open collection 0xFF05 to listen");
        }
        let recent = self.listener.last().is_some_and(|(_, seen)| seen.elapsed().is_ok_and(|age| age <= RECENT));
        if !recent {
            self.listener.wait_for_fresh(WAIT_FOR_REPORT);
        }
        let parsed = self.listener.last_report().and_then(|raw| parse(&raw));
        match (self.listener.last(), parsed) {
            (Some((percent, seen)), Some((_, charging))) => Reading::percentage(percent as i32).seen(seen).charge(if charging || cable { "charging" } else { "" }),
            _ => idle(),
        }
    }

    fn listener(&mut self) -> Option<&mut hid::Listener> {
        Some(&mut self.listener)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    #[test]
    fn the_second_byte_is_the_percentage() {
        assert_eq!(parse(&[0x09, 0x5F, 0x10, 0x04, 0x00, 0x0F, 0x0F, 0x10]), Some((95, false)));
        assert_eq!(parse(&[0x09, 0x00, 0x10]), Some((0, false)));
        assert_eq!(parse(&[0x09, 100, 0x10]), Some((100, false)));
    }

    #[test]
    fn above_100_the_mouse_is_charging() {
        assert_eq!(parse(&[0x09, 0xE1, 0x10, 0x04, 0x00, 0x0F, 0x0F, 0x10]), Some((97, true)));
        assert_eq!(parse(&[0x09, 0x80, 0x10]), Some((0, true)));
        assert_eq!(parse(&[0x09, 0xE4, 0x10]), Some((100, true)));
    }

    #[test]
    fn a_level_that_makes_no_sense_is_no_data() {
        // 101 to 127 would be a negative percentage, 229 and up more than 100.
        assert_eq!(parse(&[0x09, 101, 0x10]), None);
        assert_eq!(parse(&[0x09, 127, 0x10]), None);
        assert_eq!(parse(&[0x09, 0xE5, 0x10]), None);
        assert_eq!(parse(&[0x09, 0xFF, 0x10]), None);
        assert_eq!(parse_percent(&[0x09, 0xFF, 0x10]), None);
    }

    #[test]
    fn another_report_or_a_short_one_is_ignored() {
        assert_eq!(parse(&[0x01, 0x5F, 0x10]), None);
        assert_eq!(parse(&[0x09, 0x5F]), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn with_nothing_connected_the_mouse_is_disconnected() {
        let mut p = provider();
        let ctx = Ctx { all: &[], claimed: Vec::new() };
        assert_eq!(p.read(&ctx).status, Status::Disconnected);
        // On the cable with no vendor collection: charging, with no number.
        let all = [Collection { vid: VID, pid: PID_CABLE, usage_page: 0x0001, usage: 0x0002, ..Default::default() }];
        let ctx = Ctx { all: &all, claimed: all.iter().collect() };
        let r = p.read(&ctx);
        assert_eq!((r.status, r.percent), (Status::Charging, None));
    }
}
