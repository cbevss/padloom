// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/AttackSharkProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// The table of models and their scales comes from OpenMouse (AGPL-3.0,
// https://github.com/OpenMouse-Project/mouse-protocol, src/drivers/attackshark/hid.ts).

//! Attack Shark mice (and the Delux M600 Pro) on the 1D57:FA60 receiver. Listening only: there
//! is nothing to send, the mouse reports by itself on the dongle's collection 0x000A.
//!
//! The report is 5 bytes: `03 <model> 40 <flag> <n>`. The receiver and its IDs are the same for
//! the whole line, so only byte 1 says which mouse it is, and the scale of `n` depends on it.
//! The whole signature is checked because vendor 1D57 is a generic Beken chip many brands use:
//! without that a look-alike device could get an invented percentage.
//!
//! An idle mouse sends nothing; it reports every 2 seconds or so only while awake. So the
//! collection stays open, and a reading waits up to 3 seconds for a new report on it.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::time::Duration;

const VID: u16 = 0x1D57;
const PID_DONGLE: u16 = 0xFA60;
/// The 8K receiver, same report. Not tested on a real one.
const PID_DONGLE_8K: u16 = 0xFA65;
const PID_CABLE: u16 = 0xFA61;
const PID_CABLE_X11: u16 = 0xFA55;

const BATTERY_USAGE_PAGE: u16 = 0x000A;
const REPORT_LEN: usize = 5;
const MODEL_R1: u8 = 0x10;
const MODEL_V6: u8 = 0x24;
const WAIT_FOR_REPORT: Duration = Duration::from_secs(3);
/// A value this young is used as it is, without waiting for another.
const RECENT: Duration = Duration::from_secs(10);

/// The model in byte 1: its name, and whether `n` is in tens (R1, X6) or already a percentage.
const MODELS: &[(u8, &str, bool)] = &[
    (0x10, "Attack Shark R1", true),
    (0x85, "Attack Shark X6", true),
    (0x55, "Attack Shark X11", false),
    (0x07, "Attack Shark X11 SE", false),
    (0x20, "Delux M600 Pro", false),
    // Only ever seen at 100% (03 24 41 01 64): a direct percentage.
    (0x24, "Attack Shark V6", false),
    // FA65 receiver: 03 30 40 01 53 at a reported 83%, so a direct percentage.
    (0x30, "M900 Pro 8K", false),
];

fn model(byte: u8) -> Option<(&'static str, bool)> {
    MODELS.iter().find(|m| m.0 == byte).map(|m| (m.1, m.2))
}

fn is_battery_collection(c: &Collection) -> bool {
    c.vid == VID && (c.pid == PID_DONGLE || c.pid == PID_DONGLE_8K) && c.usage_page == BATTERY_USAGE_PAGE && c.input_len == REPORT_LEN
}

/// The signature `03 <known model> 40 .. n`. The R1 counts with any flag; the others only with
/// flag 01, as in OpenMouse.
pub(crate) fn parse_percent(r: &[u8]) -> Option<u8> {
    if r.len() < REPORT_LEN || r[0] != 0x03 {
        return None;
    }
    let (_, tenths) = model(r[1])?;
    // A full V6 sends event 0x41 (not 0x40) with 100; only that counts until another level is seen.
    let v6_full = r[1] == MODEL_V6 && r[2] == 0x41 && r[4] == 100;
    if r[2] != 0x40 && !v6_full {
        return None;
    }
    if r[1] != MODEL_R1 && r[3] != 0x01 {
        return None;
    }
    if tenths {
        return (r[4] <= 10).then(|| r[4] * 10);
    }
    (r[4] <= 100).then_some(r[4])
}

/// The model's name from the last report heard, or a plain name before any.
fn name_from(report: Option<&[u8]>) -> &'static str {
    report.filter(|r| r.len() > 1).and_then(|r| model(r[1])).map_or("Attack Shark mouse", |m| m.0)
}

struct AttackShark {
    listener: hid::Listener,
}

pub fn provider() -> Box<dyn Provider> {
    // A changed value is believed after two reports in a row.
    Box::new(AttackShark { listener: hid::Listener::new("AttackShark", is_battery_collection, parse_percent, 2) })
}

impl Provider for AttackShark {
    fn name(&self) -> &'static str {
        "AttackShark"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID_DONGLE), (VID, PID_DONGLE_8K), (VID, PID_CABLE), (VID, PID_CABLE_X11)]
    }

    /// The dongle and the cable are the same mouse: one row.
    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "attackshark:r1".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        name_from(self.listener.last_report().as_deref()).to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        // On its cable the 2.4 GHz dongle stops reporting.
        if ctx.is_present(VID, PID_CABLE) || ctx.is_present(VID, PID_CABLE_X11) {
            return Reading::charging().detail("charging; when wired the 2.4 GHz dongle doesn't transmit");
        }
        let found = ctx.find(VID, PID_DONGLE).chain(ctx.find(VID, PID_DONGLE_8K)).any(|c| is_battery_collection(c) && !hid::is_system_reserved(c.usage_page, c.usage));
        if !found {
            return Reading::disconnected().detail("dongle collection 0x000A not found");
        }
        self.listener.ensure(ctx.all);
        if !self.listener.is_listening() {
            return Reading::no_data("couldn't open collection 0x000A to listen");
        }
        let recent = self.listener.last().is_some_and(|(_, seen)| seen.elapsed().is_ok_and(|age| age < RECENT));
        if !recent {
            self.listener.wait_for_fresh(WAIT_FOR_REPORT);
        }
        match self.listener.last() {
            Some((percent, seen)) => Reading::percentage(percent as i32).seen(seen),
            None => Reading::no_data("an idle mouse doesn't transmit; move it and refresh"),
        }
    }

    fn listener(&mut self) -> Option<&mut hid::Listener> {
        Some(&mut self.listener)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_r1_reports_in_tens() {
        assert_eq!(parse_percent(&[0x03, 0x10, 0x40, 0x00, 0x07]), Some(70));
        assert_eq!(parse_percent(&[0x03, 0x10, 0x40, 0x01, 0x0A]), Some(100));
        assert_eq!(parse_percent(&[0x03, 0x10, 0x40, 0x00, 0x00]), Some(0));
        assert_eq!(parse_percent(&[0x03, 0x85, 0x40, 0x01, 8]), Some(80));
        // More than ten tens is not a level.
        assert_eq!(parse_percent(&[0x03, 0x10, 0x40, 0x00, 0x0B]), None);
    }

    #[test]
    fn the_other_models_report_a_percentage_and_need_flag_01() {
        assert_eq!(parse_percent(&[0x03, 0x55, 0x40, 0x01, 64]), Some(64));
        assert_eq!(parse_percent(&[0x03, 0x55, 0x40, 0x00, 64]), None);
        assert_eq!(parse_percent(&[0x03, 0x24, 0x40, 0x01, 64]), Some(64));
        // A real capture from the 8K receiver, at a reported 83%.
        assert_eq!(parse_percent(&[0x03, 0x30, 0x40, 0x01, 0x53]), Some(83));
        assert_eq!(parse_percent(&[0x03, 0x30, 0x40, 0x01, 101]), None);
    }

    #[test]
    fn event_41_counts_only_for_a_full_v6() {
        assert_eq!(parse_percent(&[0x03, 0x24, 0x41, 0x01, 0x64]), Some(100));
        assert_eq!(parse_percent(&[0x03, 0x24, 0x41, 0x01, 80]), None);
        assert_eq!(parse_percent(&[0x03, 0x55, 0x41, 0x01, 100]), None);
        assert_eq!(parse_percent(&[0x03, 0x10, 0x41, 0x00, 0x05]), None);
    }

    #[test]
    fn anything_else_is_no_battery_report() {
        assert_eq!(parse_percent(&[0x02, 0x10, 0x40, 0x00, 0x05]), None);
        assert_eq!(parse_percent(&[0x03, 0x11, 0x40, 0x00, 0x05]), None);
        // Too short, a mouse movement report, a model with no known scale, nothing at all.
        assert_eq!(parse_percent(&[0x03, 0x10, 0x40]), None);
        assert_eq!(parse_percent(&[0x01, 0x00, 0xFF, 0x00, 0x02]), None);
        assert_eq!(parse_percent(&[0x03, 0x4D, 0x40, 0x01, 8]), None);
        assert_eq!(parse_percent(&[]), None);
    }

    #[test]
    fn the_name_comes_from_the_model_byte() {
        assert_eq!(name_from(Some(&[0x03, 0x55, 0x40, 0x01, 64])), "Attack Shark X11");
        assert_eq!(name_from(Some(&[0x03, 0x99, 0x40, 0x01, 64])), "Attack Shark mouse");
        assert_eq!(name_from(Some(&[0x03])), "Attack Shark mouse");
        assert_eq!(name_from(None), "Attack Shark mouse");
    }

    #[test]
    fn only_the_dongles_battery_collection_is_listened_to() {
        let c = Collection { vid: VID, pid: PID_DONGLE, usage_page: 0x000A, input_len: 5, ..Default::default() };
        assert!(is_battery_collection(&c));
        assert!(is_battery_collection(&Collection { pid: PID_DONGLE_8K, ..c.clone() }));
        assert!(!is_battery_collection(&Collection { pid: PID_CABLE, ..c.clone() }));
        assert!(!is_battery_collection(&Collection { usage_page: 0x0001, ..c.clone() }));
        assert!(!is_battery_collection(&Collection { input_len: 8, ..c.clone() }));
        assert!(!is_battery_collection(&Collection { vid: 0x1D58, ..c }));
    }

    #[test]
    fn with_nothing_connected_the_mouse_is_disconnected() {
        let mut p = provider();
        let ctx = Ctx { all: &[], claimed: Vec::new() };
        assert_eq!(p.read(&ctx).status, crate::battery::Status::Disconnected);
        assert_eq!(p.display_name(&ctx), "Attack Shark mouse");
        assert_eq!(p.ids().len(), 4);
    }
}
