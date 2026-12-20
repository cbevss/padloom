// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/GameSirProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! GameSir Cyclone 2 (3537:100B, XInput mode), worked out for Joule from two USB captures of
//! GameSir Connect on Windows.
//!
//! Besides the XInput interface games use, the controller has a HID interface with 64-byte
//! reports. GameSir Connect sends output report 0x0F with F2 in byte 1 (the rest zero); after
//! the first one the controller streams input report 0x12, whose byte 36 is the battery
//! percentage. Nothing arrives on that channel before the first 0x0F F2.
//!
//! So this is a provider that asks: 0x0F F2 is sent once per reading, through `hid::Request`,
//! and the first 0x12 with a level of 1 to 100 is taken. The XInput interface is not touched.
//! Left out on purpose: the memory reads GameSir Connect does when it opens, and every
//! configuration command.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};
use std::time::{Duration, SystemTime};

/// The XInput provider needs these to leave this controller's row to this provider.
pub(crate) const VID: u16 = 0x3537;
pub(crate) const PID: u16 = 0x100B;

const REPORT_LEN: usize = 64;
const OUT_ID: u8 = 0x0F;
const BATTERY_ASK: u8 = 0xF2;
const STATE_ID: u8 = 0x12;
const LEVEL_BYTE: usize = 36;
const ASK_TIMEOUT: Duration = Duration::from_secs(1);

/// With report IDs the buffer starts at the ID (64 bytes); without them Windows puts a 0 in
/// front (65).
fn is_target(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && matches!(c.input_len, 64 | 65) && matches!(c.output_len, 64 | 65) && hid::can_ask(c)
}

/// `shift` is 1 when Windows puts a 0 in front of the report, else 0.
fn build_request(shift: usize) -> Vec<u8> {
    if shift == 0 { vec![OUT_ID, BATTERY_ASK] } else { vec![0, OUT_ID, BATTERY_ASK] }
}

/// The level, 1 to 100, from a 0x12 report. Any other report, a 0 (a lone 0 showed up once in
/// the middle of the stream: not a level) or a value above 100 is no data.
fn parse_level(r: &[u8], shift: usize) -> Option<u8> {
    let level = *r.get(shift + LEVEL_BYTE)?;
    (r[shift] == STATE_ID && (1..=100).contains(&level)).then_some(level)
}

struct GameSir;

impl Provider for GameSir {
    fn name(&self) -> &'static str {
        "GameSir"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID)]
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "gamesir:cyclone2".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "GameSir Cyclone 2".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        if !ctx.is_present(VID, PID) {
            return Reading::disconnected().detail("controller not present");
        }
        let Some(target) = ctx.all.iter().find(|c| is_target(c)) else {
            return Reading::no_data("couldn't find the controller's GameSir channel");
        };
        let shift = target.output_len - REPORT_LEN;
        if let Some(mut session) = hid::Request::open(&[target]) {
            let reply = session.ask(target, &build_request(shift), &|r: &[u8]| parse_level(r, shift).is_some(), ASK_TIMEOUT);
            if let Some(level) = reply.as_deref().and_then(|r| parse_level(r, shift)) {
                return Reading::percentage(level as i32).seen(SystemTime::now());
            }
        }
        Reading::no_data("the controller didn't answer; the request may not be permitted, or GameSir Connect may be holding the channel")
    }
}

pub fn provider() -> Box<dyn Provider> {
    Box::new(GameSir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    /// A state report as captured, with the level in byte 36.
    fn state(level: u8) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        (r[0], r[1], r[2], r[3], r[4], r[5]) = (0x12, 0x80, 0x80, 0x7F, 0x80, 0x0F);
        (r[36], r[37], r[38], r[39]) = (level, 0x02, 0xFF, 0x44);
        r
    }

    fn channel(input_len: usize, output_len: usize) -> Collection {
        Collection { path: "test-gamesir".into(), vid: VID, pid: PID, usage_page: 0xFF00, usage: 1, input_len, output_len, ..Default::default() }
    }

    #[test]
    fn the_question_is_0f_f2_with_or_without_a_report_id() {
        assert_eq!(build_request(0), [0x0F, 0xF2]);
        assert_eq!(build_request(1), [0x00, 0x0F, 0xF2]);
    }

    #[test]
    fn the_level_is_byte_36_of_the_state_report() {
        // The two captures: GameSir Connect was showing 58% and 48%.
        assert_eq!(parse_level(&state(58), 0), Some(58));
        // With the 0 Windows puts in front, everything moves along by one.
        let mut shifted = vec![0u8];
        shifted.extend(state(48));
        assert_eq!(parse_level(&shifted, 1), Some(48));
        assert_eq!(parse_level(&state(1), 0), Some(1));
        assert_eq!(parse_level(&state(100), 0), Some(100));
    }

    #[test]
    fn anything_that_is_not_a_level_is_no_data() {
        assert_eq!(parse_level(&state(0), 0), None, "a lone 0 in the stream");
        assert_eq!(parse_level(&state(101), 0), None);
        assert_eq!(parse_level(&state(255), 0), None);
        // The reply to a memory read is not the battery.
        let mut other = state(58);
        other[0] = 0x10;
        assert_eq!(parse_level(&other, 0), None);
        // Read with the wrong shift, the ID isn't where it should be.
        assert_eq!(parse_level(&state(58), 1), None);
        assert_eq!(parse_level(&state(58)[..36], 0), None, "too short");
        assert_eq!(parse_level(&[], 0), None, "empty");
    }

    #[test]
    fn only_the_cyclone_2_in_xinput_mode_is_claimed() {
        assert_eq!(provider().ids(), [(0x3537, 0x100B)]);
        assert_eq!(provider().logical_key(VID, PID), "gamesir:cyclone2");
        assert!(is_target(&channel(64, 64)) && is_target(&channel(65, 65)));
        assert!(!is_target(&channel(64, 32)) && !is_target(&channel(20, 64)));
        assert!(!is_target(&Collection { pid: 0x1234, ..channel(64, 64) }));
        // The system's own keyboard collection is never a channel to ask on.
        assert!(!is_target(&Collection { usage_page: 1, usage: 6, ..channel(64, 64) }));
    }

    #[test]
    fn without_the_controller_or_its_channel_nothing_is_asked() {
        let ctx = Ctx { all: &[], claimed: Vec::new() };
        assert_eq!(provider().read(&ctx).status, Status::Disconnected);
        // Present, but only through a collection that is not the GameSir channel.
        let all = [channel(20, 0)];
        let ctx = Ctx { all: &all, claimed: all.iter().collect() };
        let r = provider().read(&ctx);
        assert_eq!((r.status, r.percent), (Status::NoData, None));
    }
}
