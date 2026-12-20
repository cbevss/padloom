// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/BlackSharkProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
//
// The framing matches what openrazer (PR 2794) and HaloBattery (#367) document, as credited
// upstream: the format only, no code copied.

//! Razer BlackShark V3 on its 2.4 GHz dongle (1532:057A). Read only.
//!
//! The format (report 0x02 of 64 bytes, collection 0xFF14), checked upstream against a real
//! capture with the headset at 35%:
//!   02 02 60 00 00 00 05 00 00 80 21 01 01 <bat> ...
//!   [10] class 0x21 (battery)  [11] 01 answer  [12] 01 argument  [13] the percentage itself
//! The headset sends this report on its own when it turns on or off; between readings Padloom
//! only listens. Each reading asks ONE question through `hid::Request`, which needs the
//! brand's permission and respects "listen only".

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::time::{Duration, SystemTime};

const VID: u16 = 0x1532;
const PID: u16 = 0x057A;
const VENDOR_USAGE_PAGE: u16 = 0xFF14;
const REPORT_LENGTH: usize = 64;
const ASK_TIMEOUT: Duration = Duration::from_millis(1500);

fn is_target(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && c.usage_page == VENDOR_USAGE_PAGE && c.input_len == REPORT_LENGTH
}

pub fn provider() -> Box<dyn Provider> {
    Box::new(BlackShark { listener: hid::Listener::new("BlackShark", is_target, parse_percent, 1) })
}

struct BlackShark {
    listener: hid::Listener,
}

impl Provider for BlackShark {
    fn name(&self) -> &'static str {
        "BlackShark"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID)]
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "razer:blackshark v3".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "Razer BlackShark V3".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        if !ctx.is_present(VID, PID) {
            return Reading::disconnected().detail("BlackShark V3 dongle not present");
        }
        self.listener.ensure(ctx.all);

        // One question for each reading, never in a loop: the author of the openrazer driver
        // reports that asking often restarts the headset. Without permission, or when only
        // listening, the question isn't sent and what the listener already heard counts.
        if let Some(target) = ctx.all.iter().find(|c| is_target(c)) {
            if let Some(mut request) = hid::Request::open(&[target]) {
                let reply = request.ask(target, &build_request(), &|r: &[u8]| parse_percent(r).is_some(), ASK_TIMEOUT);
                if let Some(asked) = reply.and_then(|r| parse_percent(&r)) {
                    return Reading::percentage(asked as i32).seen(SystemTime::now());
                }
            }
        }

        if let Some((percent, seen)) = self.listener.last() {
            return Reading::percentage(percent as i32).seen(seen);
        }
        Reading::no_data(if self.listener.is_listening() {
            "the value arrives when the headset or Synapse reports battery; switch the headset on"
        } else {
            "couldn't open collection 0xFF14 to listen"
        })
    }

    fn listener(&mut self) -> Option<&mut hid::Listener> {
        Some(&mut self.listener)
    }
}

/// The battery question: 02 00 60 00 00 00 04 00 00 80 21 00 00 .. with byte 62 the XOR of
/// bytes 0 to 61. Checked upstream on a real device: one question, one answer 21 01 01 <bat>.
fn build_request() -> [u8; REPORT_LENGTH] {
    let mut r = [0u8; REPORT_LENGTH];
    r[0] = 0x02;
    r[2] = 0x60;
    r[6] = 0x04;
    r[9] = 0x80;
    r[10] = 0x21;
    r[62] = r[..62].iter().fold(0, |x, b| x ^ b);
    r
}

/// Report 02, class 0x21, an answer (01), one argument, a percentage of 100 or less; anything
/// else is nothing.
fn parse_percent(r: &[u8]) -> Option<u8> {
    if r.len() < REPORT_LENGTH {
        return None;
    }
    if r[0] != 0x02 || r[10] != 0x21 || r[11] != 0x01 || r[12] != 0x01 {
        return None;
    }
    (r[13] <= 100).then(|| r[13])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 02 02 60 .. 80 21 01 01 <bat>: the real capture had 35%.
    fn report(class: u8, sub: u8, arg: u8, battery: u8, len: usize) -> Vec<u8> {
        let mut r = vec![0u8; len];
        for (i, b) in [(0, 0x02), (1, 0x02), (2, 0x60), (6, 0x05), (9, 0x80)] {
            r[i] = b;
        }
        if len > 13 {
            r[10] = class;
            r[11] = sub;
            r[12] = arg;
            r[13] = battery;
        }
        r
    }

    #[test]
    fn the_battery_report_gives_the_percentage_itself() {
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 0x23, 64)), Some(35));
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 100, 64)), Some(100));
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 0, 64)), Some(0));
    }

    #[test]
    fn anything_else_is_no_data() {
        // Above 100.
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 101, 64)), None);
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 255, 64)), None);
        // Another class, a push (sub 02), another argument count, another report ID.
        assert_eq!(parse_percent(&report(0x5C, 0x01, 0x01, 0x23, 64)), None);
        assert_eq!(parse_percent(&report(0x21, 0x02, 0x01, 0x23, 64)), None);
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x02, 0x23, 64)), None);
        let mut other = report(0x21, 0x01, 0x01, 0x23, 64);
        other[0] = 0x03;
        assert_eq!(parse_percent(&other), None);
        // Too short, even with the battery bytes in place, and empty.
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 0x23, 13)), None);
        assert_eq!(parse_percent(&report(0x21, 0x01, 0x01, 0x23, 63)), None);
        assert_eq!(parse_percent(&[]), None);
    }

    #[test]
    fn the_question_is_the_one_checked_on_a_real_device() {
        let ask = build_request();
        assert_eq!((ask.len(), ask[0], ask[2], ask[6], ask[9], ask[10]), (64, 0x02, 0x60, 0x04, 0x80, 0x21));
        assert_eq!((ask[62], ask[63]), (0xC7, 0x00));
        // Every other byte is zero, and the question is never mistaken for an answer.
        assert_eq!(ask.iter().filter(|b| **b != 0).count(), 6);
        assert_eq!(parse_percent(&ask), None);
    }

    #[test]
    fn only_the_blackshark_dongle_is_claimed() {
        let mut p = provider();
        assert_eq!(p.ids(), vec![(0x1532, 0x057A)]);
        assert_eq!(p.logical_key(0x1532, 0x057A), "razer:blackshark v3");
        assert!(p.listener().is_some_and(|l| !l.is_listening() && l.last().is_none()));
        let dongle = Collection { vid: VID, pid: PID, usage_page: 0xFF14, input_len: 64, ..Default::default() };
        assert!(is_target(&dongle));
        assert!(!is_target(&Collection { input_len: 65, ..dongle.clone() }));
        assert!(!is_target(&Collection { usage_page: 0xFF00, ..dongle }));
    }
}
