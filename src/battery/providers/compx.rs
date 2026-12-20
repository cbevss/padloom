// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/CompxProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// The report format and the table of names come from OpenMouse (AGPL-3.0,
// https://github.com/OpenMouse-Project/mouse-protocol; the atk, vgn, dareu and pulsar drivers
// and its catalogue, generated from the ATK HUB app). Only the format is used, no code.

//! The "report 8 protocol" of Compx/Beken chips, common in Chinese mice: ATK, VXE, VGN, Dareu,
//! Pulsar, G-Wolves (the HTX Ultra generation), Hitscan, and GravaStar, Scyrox and Lamzu
//! Atlantis on vendor 3554. One question for each reading, through `hid::Request`, on the vendor
//! collection that has a 16-byte report 0x08 both ways.
//!
//! Report 0x08, 16 bytes: `[0]` command, `[1..14]` data, `[15]` checksum, which is
//! `0x55 - (0x08 + the sum of bytes 0..14)` in 8 bits. The battery is command 0x04; the reply
//! has `[4]` length, `[5]` percentage, `[6]` charging, `[7..8]` millivolts.
//!
//! IDs shared by several models get the name they have in common. 373B:11FE is outside the
//! OpenMouse catalogue and was checked on a real mouse (8K NANO receiver). The G-Wolves 3854
//! receiver serves its whole generation; the other G-Wolves IDs are the mice on their cable.

use super::{aula_f75, chinese_brands};
use crate::battery::hid::{self, Collection};
use crate::battery::known;
use crate::battery::{Entry, Kind, Origin, Reading, Standalone};
use std::time::Duration;

const VID_ATK: u16 = 0x373B;
const VID_COMPX: u16 = 0x3554;
const VID_PULSAR: u16 = 0x3710;
const VID_DAREU: u16 = 0x260D;
const VID_GWOLVES: u16 = 0x33E4;
const VID_HITSCAN: u16 = 0x3770;
const REPORT_ID: u8 = 0x08;
const CMD_BATTERY: u8 = 0x04;
/// The report on the wire: its ID, then the 16 bytes.
const WIRE_LEN: usize = 17;
const ASK_TIMEOUT: Duration = Duration::from_millis(500);

/// Pulsar mice that speak another protocol (Pro and XS1): left out.
const PULSAR_OTHER: &[u16] = &[0x5405, 0x3404, 0x3409, 0x3410, 0x5402, 0x5403];

const NAMES: &[((u16, u16), &str)] = &[
    ((0x3554, 0xF502), "ATK Dragonfly F1 PRO"),
    ((0x3554, 0xF506), "ATK Dragonfly F1"),
    ((0x3554, 0xF50A), "ATK Dragonfly"),
    ((0x3554, 0xF58C), "VXE R1 PRO"),
    ((0x3554, 0xF58F), "VXE (mouse)"),
    ((0x3554, 0xF527), "Zaopin ZPW MAX (8K)"),
    ((0x373B, 0x1014), "ATK F1 PRO"),
    ((0x373B, 0x1015), "ATK F1 PRO MAX"),
    ((0x373B, 0x1016), "ATK X1 PRO"),
    ((0x373B, 0x1017), "ATK X1 PRO MAX"),
    ((0x373B, 0x1018), "ATK Z1 PRO"),
    ((0x373B, 0x1019), "ATK Z1 PRO MAX"),
    ((0x373B, 0x102E), "ATK F1 Ultimate"),
    ((0x373B, 0x102F), "ATK X1 Ultra"),
    ((0x373B, 0x1030), "ATK FIERCE X"),
    ((0x373B, 0x103C), "ATK F1 Ultra"),
    ((0x373B, 0x103D), "ATK X1 Ultimate"),
    ((0x373B, 0x103E), "MAD R MAJOR"),
    ((0x373B, 0x103F), "MAD R"),
    ((0x373B, 0x1045), "ATK F1 EXTREME"),
    ((0x373B, 0x104A), "ATK Z1 Ultra"),
    ((0x373B, 0x104B), "MAD R +"),
    ((0x373B, 0x104C), "MAD R MAJOR+"),
    ((0x373B, 0x105B), "ATK F1 LEVIATAN"),
    ((0x373B, 0x1065), "VXE R1 NK"),
    ((0x373B, 0x1066), "VXE R1 NK"),
    ((0x373B, 0x1084), "VXE R1S+"),
    ((0x373B, 0x1086), "ATK U2 MINI"),
    ((0x373B, 0x1087), "ATK U2 Ultimate"),
    ((0x373B, 0x10AC), "ATK U2 Ultra"),
    ((0x373B, 0x10C7), "VXE R1 NK"),
    ((0x373B, 0x10C8), "VXE R1 NK"),
    ((0x373B, 0x10D8), "ATK X1"),
    ((0x373B, 0x10E7), "VXE V3 NK"),
    ((0x373B, 0x10E8), "VXE V3 PRO NK"),
    ((0x373B, 0x10E9), "ATK X1 EXTREME"),
    ((0x373B, 0x10EC), "ATK U2 Pro"),
    ((0x373B, 0x10FD), "ATK Y9 PRO MAX"),
    ((0x373B, 0x1106), "ATK X1 S NK"),
    ((0x373B, 0x1107), "ATK X1 SE NK"),
    ((0x373B, 0x110D), "ATK U2 Plus NK"),
    ((0x373B, 0x110E), "ATK U2 NK"),
    ((0x373B, 0x1115), "ATK A9 Plus NK"),
    ((0x373B, 0x1116), "ATK A9 NK"),
    ((0x373B, 0x1117), "ATK A9 Pro Max"),
    ((0x373B, 0x1119), "ATK A9 Ultra"),
    ((0x373B, 0x112D), "ATK A9 Pro"),
    ((0x373B, 0x112E), "ATK Y9 Pro"),
    ((0x373B, 0x1135), "ATK A9 SE NK"),
    ((0x373B, 0x113E), "ATK X1 Lite"),
    ((0x373B, 0x113F), "ATK X1E"),
    ((0x373B, 0x1147), "ATK A9 PRO MAX"),
    ((0x373B, 0x1149), "ATK U2 SE NK"),
    ((0x373B, 0x114A), "DRAGONFLY F1 V2 Plus NK"),
    ((0x373B, 0x114B), "DRAGONFLY F1 V2 NK"),
    ((0x373B, 0x114C), "DRAGONFLY F1 V2 SE NK"),
    ((0x373B, 0x1154), "ATK ZERO"),
    ((0x373B, 0x1157), "ATK A9"),
    ((0x373B, 0x1158), "ATK U2 Pro Max"),
    ((0x373B, 0x115B), "ATK Y9 Plus NK"),
    ((0x373B, 0x115C), "ATK Y9 NK"),
    ((0x373B, 0x115D), "ATK Y9 SE NK"),
    ((0x373B, 0x1175), "DRAGONFLY F1 V2 Pro"),
    ((0x373B, 0x11A0), "ATK A9 X"),
    ((0x373B, 0x11A6), "ATK Duckbill Ultra"),
    ((0x373B, 0x11AA), "ATK U2"),
    ((0x373B, 0x11AB), "DRAGONFLY F1 V2 PRO MAX"),
    ((0x373B, 0x11B6), "ATK A9 Ultimate"),
    ((0x373B, 0x11CC), "ATK ZERO EX"),
    ((0x373B, 0x11CF), "ATK Y9 Ultimate"),
    ((0x373B, 0x11D2), "VXE R1 UlTRA"),
    ((0x373B, 0x11DB), "ATK A9 Pro Max 2.0 NK"),
    ((0x373B, 0x11DD), "ATK A9 Ultra Max 2.0"),
    ((0x373B, 0x11E3), "ATK F1 EXTREME 2.0"),
    ((0x373B, 0x11E4), "ATK F1 Ultimate 2.0"),
    ((0x373B, 0x11E5), "ATK X1 EXTREME 2.0"),
    ((0x373B, 0x11E7), "ATK X1 Ultimate 2.0"),
    ((0x373B, 0x11EC), "ATK X1 Ultra Max 2.0"),
    ((0x373B, 0x11ED), "ATK F1 Ultra Max 2.0"),
    ((0x373B, 0x11F0), "ATK F1 LEVIATAN 2.0"),
    ((0x373B, 0x11F2), "ATK A9 Ultra Max 2.0 Tri-Mode"),
    ((0x373B, 0x11F3), "ATK A9 NB ULTRA"),
    ((0x373B, 0x11F5), "ATK U2 Ultimate 2.0"),
    ((0x373B, 0x11F6), "ATK U2 Mini 2.0"),
    ((0x373B, 0x11F7), "ATK U2 Ultra Max 2.0"),
    ((0x373B, 0x11F9), "VXE R1 Ultra"),
    ((0x373B, 0x11FE), "ATK A9 Ultra V2"),
    ((0x373B, 0x1201), "ATK Z1 Ultimate 2.0"),
    ((0x373B, 0x120A), "ATK A9 Air"),
    ((0x373B, 0x120B), "ATK X1 EXTREME GT"),
    ((0x373B, 0x120D), "ATK Ghost EXTREME"),
    ((0x373B, 0x120E), "ATK Ghost Ultimate"),
    ((0x373B, 0x1211), "ATK A9 Ultimate 3.0"),
    ((0x373B, 0x1213), "VXE V3 NK"),
    ((0x373B, 0x1214), "VXE V3 PRO NK"),
    ((0x373B, 0x1215), "VXE V3 Plus"),
    ((0x373B, 0x121F), "VXE R1 S NK"),
    ((0x373B, 0x1222), "ATK A9 SE NK"),
    ((0x373B, 0x1223), "ATK A9 NK"),
    ((0x373B, 0x1224), "ATK A9 Plus NK"),
    ((0x373B, 0x1230), "ATK Duckbill EXTREME"),
    ((0x373B, 0x123A), "ATK Ghost Ultimate"),
    ((0x373B, 0x1245), "ATK A9 NB"),
    ((0x373B, 0x1248), "VXE X3"),
    ((0x373B, 0x1249), "VXE X3 Pro"),
    ((0x373B, 0x124A), "VXE X3 Turbo"),
    ((0x373B, 0x124C), "VXE R1 NK"),
    ((0x373B, 0x124D), "VXE R1 S NK"),
    ((0x373B, 0x124E), "ATK ZERO"),
    ((0x373B, 0x1251), "ATK A9 Mini +"),
    ((0x373B, 0x1256), "ATK A9 Mini"),
    ((0x373B, 0x125A), "ATK A9 Mini"),
    ((0x373B, 0x1263), "ATK A9 Plus NK"),
    ((0x373B, 0x1264), "ATK A9 Pro Max 2.0 NK"),
    ((0x373B, 0x1266), "ATK X EXTREME"),
    ((0x373B, 0x1268), "ATK A9 Mini"),
    ((0x373B, 0x1269), "ATK A9 Mini +"),
    ((0x373B, 0x126C), "ATK U2 Plus NK"),
    ((0x373B, 0x126D), "ATK U2 Pro Max"),
    ((0x373B, 0x126E), "ATK F1 Ultra Max 2.0"),
    ((0x373B, 0x126F), "ATK A9 Ultra Max 2.0"),
    ((0x373B, 0x1270), "ATK A9 Ultra Max 2.0 Tri-Mode"),
    ((0x373B, 0x1271), "VXE R1"),
    ((0x373B, 0x1272), "VXE R1 PRO"),
    ((0x373B, 0x1273), "VXE R1 PRO MAX"),
    ((0x373B, 0x1274), "ATK X1 Ultra Max 2.0"),
    ((0x373B, 0x127B), "VXE V3 PRO Max"),
    ((0x373B, 0x127C), "ATK X1 Air +"),
    ((0x373B, 0x127E), "ATK A9 Ultimate +"),
    ((0x373B, 0x127F), "ATK A9 Air +"),
    ((0x373B, 0x1282), "ATK Duckbill ELITE"),
    ((0x373B, 0x1285), "ATK X1 EXTREME 2.0 +"),
    ((0x373B, 0x1286), "ATK X1 Ultimate 2.0 +"),
    ((0x373B, 0x1287), "ATK A9 Ultimate +"),
    ((0x373B, 0x1288), "ATK A9 Air +"),
    ((0x373B, 0x1289), "ATK ZERO EX +"),
    ((0x373B, 0x128A), "ATK Ghost EXTREME +"),
    ((0x373B, 0x128B), "ATK Ghost Ultimate +"),
    ((0x373B, 0x128C), "ATK U2 Ultimate 2.0 +"),
    ((0x373B, 0x128D), "ATK U2 Mini 2.0 +"),
    ((0x373B, 0x128E), "ATK A9 Mini +"),
    ((0x373B, 0x128F), "ATK A9 Ultra Max 2.0 +"),
    ((0x373B, 0x1292), "ATK A9 Ultimate +"),
    ((0x373B, 0x1293), "ATK A9 Air +"),
    ((0x373B, 0x1296), "ATK PHANTOM ULTIMATE"),
    ((0x373B, 0x1299), "ATK X1 SE Nearlink"),
    ((0x373B, 0x129A), "VXE R1 PRO MAX 2.0 NK"),
    ((0x373B, 0x129B), "ATK F1 V3 EXTREME +"),
    ((0x373B, 0x129C), "ATK F1 Ultimate 2.0 +"),
    ((0x373B, 0x129D), "ATK F1 V3 LEVIATAN +"),
    ((0x373B, 0x129E), "ATK ZERO +"),
    ((0x373B, 0x12A2), "ATK X1 Air +"),
    ((0x373B, 0x12A7), "ATK F1 V3 ULTIMATE +"),
    ((0x373B, 0x12A8), "ATK F1 V3 ULTIMATE +"),
    ((0x373B, 0x12A9), "ATK F1 V3 ULTIMATE +"),
    ((0x373B, 0x12AB), "ATK A9 NB ULTRA +"),
    ((0x373B, 0x12AF), "ATK Y9 Ultimate +"),
    ((0x373B, 0x12B0), "ATK Z1 Ultimate 2.0 +"),
    ((0x373B, 0x12B1), "VXE R2 SE NK"),
    ((0x373B, 0x12B3), "ATK A9 Ultimate Silent"),
    ((0x373B, 0x12B4), "ATK X1 Ultimate 2.0 Silent"),
    ((0x373B, 0x12BF), "VXE R1SE+ Silent"),
    ((0x373B, 0x12C6), "ATK A9 Wireless Charging"),
    ((0x373B, 0x12CE), "ATK PHANTOM ULTIMATE"),
    ((0x373B, 0x12D0), "ATK A9 NB ULTRA"),
    ((0x373B, 0x12D2), "VXE V3 NK"),
    ((0x373B, 0x12D7), "Flow 7"),
    ((0x373B, 0x12D9), "ATK X1 ULTIMATE 2.0+"),
    ((0x373B, 0x12DC), "VXE R1 SE+"),
    ((0x373B, 0x12DE), "ATK X1 Ultra Max 2.0 + Tri-Mode"),
    ((0x373B, 0x12E1), "VXE T1"),
    ((0x373B, 0x12E3), "ATK U2 Plus NK"),
    ((0x373B, 0x12EC), "ATK X1 Air+"),
    ((0x373B, 0x12F1), "ATK A9 Ultimate +"),
    ((0x373B, 0x12FA), "ATK F1 V3 ULTIMATE"),
    ((0x373B, 0x12FF), "ATK X1 Ultra Max 2.0"),
    ((0x373B, 0x1300), "ATK A9 Plus NK"),
    ((0x373B, 0x1301), "ATK A9 Pro Max 2.0 NK"),
    ((0x373B, 0x1304), "ATK F1 V3 ULTIMATE+"),
    ((0x373B, 0x1305), "ATK A9 3.0 NK"),
    ((0x373B, 0x1306), "VXE V3 PRO NK"),
    ((0x373B, 0x1307), "ATK F1 V3 Ultra Max"),
    ((0x373B, 0x1308), "ATK F1 V3 ULTIMATE+"),
    ((0x373B, 0x130E), "ATK X1 SE NK"),
    ((0x373B, 0x130F), "ATK A9 SE 3.0 NK"),
    ((0x373B, 0x1310), "VXE R1 S NK"),
    ((0x373B, 0x1311), "VXE R1N NK"),
    ((0x373B, 0x1312), "ATK PHANTOM ULTIMATE"),
    ((0x373B, 0x1314), "ATK A9 Ultimate"),
    ((0x373B, 0x1319), "VXE R1 SE+"),
    ((0x373B, 0x131A), "ATK X1 S NK"),
    ((0x373B, 0x132B), "MAD R"),
    ((0x373B, 0x1337), "ATK A9 Plus 3.0 NK"),
    ((0x373B, 0x1338), "ATK A9 Pro Max 3.0 NK"),
    ((0x373B, 0x1085), "VXE R1 SE (receiver)"),
    ((0x373B, 0x10C9), "ATK NK receiver"),
    ((0x3554, 0xF58A), "VXE R1 PRO MAX (receiver)"),
    ((0x3554, 0xF58E), "VXE R1 (receiver)"),
    ((0x3554, 0xFB56), "VGN Dragonfly F2 Master+ (receiver)"),
    ((0x3554, 0xFB57), "VGN Dragonfly F2 Master+"),
    ((0x260D, 0x1114), "Dareu A950 PRO Mg (receiver)"),
    ((0x260D, 0x1117), "Dareu A950 PRO Mg"),
    ((0x33E4, 0x3854), "G-Wolves (receiver)"),
    ((0x33E4, 0x5618), "G-Wolves HTX Ultra"),
    ((0x33E4, 0x5619), "G-Wolves HTX Ultra"),
    ((0x33E4, 0x5219), "G-Wolves HTS Plus Pro"),
    ((0x33E4, 0x5418), "G-Wolves HTS Plus"),
    ((0x33E4, 0x5419), "G-Wolves HTS Plus"),
    ((0x33E4, 0x4718), "G-Wolves Lycan"),
    ((0x33E4, 0x4719), "G-Wolves Lycan"),
    ((0x33E4, 0x3619), "G-Wolves Fenrir Pro"),
    ((0x33E4, 0x2719), "G-Wolves HTX Mini"),
    ((0x33E4, 0x4219), "G-Wolves WARG"),
    ((0x33E4, 0x2619), "G-Wolves HTX Mini Asym"),
    ((0x33E4, 0x3519), "G-Wolves Fenrir Asym"),
    ((0x33E4, 0x001A), "G-Wolves HT-S ACE"),
    ((0x33E4, 0x00AA), "G-Wolves HT-S ACE"),
    ((0x3770, 0x0100), "Hitscan"),
    ((0x3770, 0x0200), "Hitscan (receiver)"),
    ((0x3770, 0x0300), "Hitscan (8K receiver)"),
];

fn known_name(vid: u16, pid: u16) -> Option<&'static str> {
    NAMES.iter().find(|(id, _)| *id == (vid, pid)).map(|(_, name)| *name)
}

pub(super) fn handles(vid: u16, pid: u16) -> bool {
    match vid {
        VID_ATK | VID_GWOLVES | VID_HITSCAN => known_name(vid, pid).is_some(),
        // The AULA F75's receiver belongs to its own provider.
        VID_COMPX => pid != aula_f75::WIRELESS_PID,
        VID_PULSAR => !PULSAR_OTHER.contains(&pid),
        VID_DAREU => pid == 0x1114 || pid == 0x1117,
        _ => false,
    }
}

fn brand(vid: u16) -> &'static str {
    match vid {
        VID_ATK => "ATK",
        VID_PULSAR => "Pulsar",
        VID_DAREU => "Dareu",
        VID_GWOLVES => "G-Wolves",
        VID_HITSCAN => "Hitscan",
        _ => "VGN/VXE",
    }
}

/// The name from the table, or else what the device calls itself, with its brand in front.
fn display_name(vid: u16, pid: u16, product: Option<&str>) -> String {
    if let Some(name) = known_name(vid, pid) {
        return name.to_string();
    }
    let brand = brand(vid);
    match product {
        Some(p) if p.to_lowercase().contains(&brand.to_lowercase()) => p.to_string(),
        Some(p) => format!("{brand} {p}"),
        None => format!("{brand} mouse"),
    }
}

pub(crate) fn checksum(frame: &[u8]) -> u8 {
    let sum = frame.iter().take(15).fold(REPORT_ID, |sum, b| sum.wrapping_add(*b));
    0x55u8.wrapping_sub(sum)
}

pub(crate) fn build_payload(cmd: u8) -> [u8; 16] {
    let mut p = [0u8; 16];
    p[0] = cmd;
    p[15] = checksum(&p);
    p
}

/// A 16-byte frame (without the report ID) that answers the battery question.
pub(crate) fn is_battery_frame(f: &[u8]) -> bool {
    f.len() >= 16 && f[0] == CMD_BATTERY && f[15] == checksum(f)
}

pub(crate) fn parse_battery(f: &[u8]) -> Reading {
    if f.len() < 16 {
        return Reading::no_data("the mouse didn't report its level");
    }
    let length = f[4].min(10);
    if length < 1 {
        return Reading::no_data("the mouse didn't report its level");
    }
    let charging = length >= 2 && f[6] != 0;
    // A value that makes no sense never becomes 100%.
    if f[5] > 100 {
        return chinese_brands::out_of_range();
    }
    Reading::percentage(f[5] as i32).charge(if charging { "charging" } else { "" })
}

fn is_battery_reply(r: &[u8]) -> bool {
    r.len() >= WIRE_LEN && r[0] == REPORT_ID && is_battery_frame(&r[1..WIRE_LEN])
}

fn read(cols: &[&Collection]) -> Reading {
    // The channel: report 0x08 both ways, FF02/0002 first if the mouse has it.
    fn fits(c: &&Collection) -> bool {
        c.usage_page >= 0xFF00 && c.output_len == WIRE_LEN && c.input_len == WIRE_LEN
    }
    let preferred = cols.iter().copied().filter(fits).find(|c| (c.usage_page, c.usage) == (0xFF02, 0x0002));
    let Some(target) = preferred.or_else(|| cols.iter().copied().find(fits)) else {
        return Reading::no_data("couldn't find this mouse's battery channel");
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return Reading::no_data("the battery channel didn't open");
    };
    let mut request = [0u8; WIRE_LEN];
    request[0] = REPORT_ID;
    request[1..].copy_from_slice(&build_payload(CMD_BATTERY));
    match session.ask(target, &request, &|r: &[u8]| is_battery_reply(r), ASK_TIMEOUT) {
        Some(reply) => parse_battery(&reply[1..WIRE_LEN]),
        None => Reading::no_data("the mouse didn't answer; it may be asleep, move it and refresh"),
    }
}

struct Compx;

pub fn provider() -> Box<dyn Standalone> {
    Box::new(Compx)
}

impl Standalone for Compx {
    fn name(&self) -> &'static str {
        "Compx"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        handles(vid, pid)
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        // One row for each device, in the order they were found.
        let mut groups: Vec<((u16, u16), Vec<&Collection>)> = Vec::new();
        for c in all.iter().filter(|c| handles(c.vid, c.pid)) {
            match groups.iter_mut().find(|g| g.0 == (c.vid, c.pid)) {
                Some(g) => g.1.push(c),
                None => groups.push(((c.vid, c.pid), vec![c])),
            }
        }
        let mut entries = Vec::new();
        for ((vid, pid), cols) in groups {
            let product = cols.iter().map(|c| c.product.as_str()).find(|p| !p.trim().is_empty());
            let name = display_name(vid, pid, product);
            let mut e = Entry::new(&format!("compx:{vid:04X}:{pid:04X}"), &name, read(&cols));
            e.hardware_id = known::id(vid, pid);
            e.provider = "Compx";
            e.kind = Kind::Mouse;
            e.origin = Origin::Dongle;
            entries.push(e);
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    fn reply(length: u8, percent: u8, charging: u8) -> [u8; 16] {
        let mut f = [0u8; 16];
        f[0] = 0x04;
        f[4] = length;
        f[5] = percent;
        f[6] = charging;
        f[15] = checksum(&f);
        f
    }

    #[test]
    fn the_battery_question_is_command_4_with_its_checksum() {
        let p = build_payload(0x04);
        assert_eq!((p[0], p[15]), (0x04, 0x49));
        assert!(p[1..15].iter().all(|b| *b == 0));
    }

    #[test]
    fn a_valid_reply_gives_the_percentage_and_the_charging_state() {
        let f = reply(4, 77, 1);
        assert!(is_battery_frame(&f));
        let r = parse_battery(&f);
        assert_eq!((r.percent, r.charge_text.as_deref()), (Some(77), Some("charging")));
        let r = parse_battery(&reply(4, 77, 0));
        assert_eq!((r.percent, r.charge_text), (Some(77), None));
        // With one byte of data there is no charging byte to believe.
        assert_eq!(parse_battery(&reply(1, 30, 1)).charge_text, None);
        assert_eq!(parse_battery(&reply(4, 0, 0)).percent, Some(0));
    }

    #[test]
    fn a_reply_with_the_wrong_checksum_is_turned_down() {
        let mut bad = reply(4, 77, 1);
        bad[5] = 78;
        assert!(!is_battery_frame(&bad));
        assert!(!is_battery_frame(&bad[..15]) && !is_battery_frame(&[]));
        // The whole report, with its ID in front.
        let mut wire = [0u8; 17];
        wire[0] = 0x08;
        wire[1..].copy_from_slice(&reply(4, 77, 1));
        assert!(is_battery_reply(&wire));
        wire[0] = 0x09;
        assert!(!is_battery_reply(&wire) && !is_battery_reply(&wire[..16]));
    }

    #[test]
    fn a_level_out_of_range_is_no_data_never_100() {
        for bad in [101u8, 0xC8, 0xFF] {
            let f = reply(4, bad, 1);
            assert!(is_battery_frame(&f));
            let r = parse_battery(&f);
            assert_eq!((r.status, r.percent), (Status::NoData, None), "{bad}");
        }
        // No data bytes, or a reply cut short: nothing to read.
        assert_eq!(parse_battery(&reply(0, 50, 0)).status, Status::NoData);
        assert_eq!(parse_battery(&[0x04, 0, 0, 0, 4, 50]).status, Status::NoData);
    }

    #[test]
    fn it_answers_for_its_brands_and_leaves_the_others_alone() {
        assert!(handles(0x373B, 0x1085) && handles(0x3554, 0xFB56) && handles(0x3710, 0x1234) && handles(0x260D, 0x1114));
        assert!(handles(0x33E4, 0x3854) && handles(0x3770, 0x0200));
        // Pulsar on another protocol, the AULA F75 receiver, the ATK Pixart dongle, unknown IDs.
        assert!(!handles(0x3710, 0x5405) && !handles(0x3554, 0xFA09) && !handles(0x373B, 0x10F0) && !handles(0x373B, 0x107C));
        assert!(!handles(0x260D, 0x0001) && !handles(0x33E4, 0x0001) && !handles(0x046D, 0xC547));
    }

    #[test]
    fn no_id_is_listed_twice() {
        for (i, (id, _)) in NAMES.iter().enumerate() {
            assert!(!NAMES[..i].iter().any(|(other, _)| other == id), "{:04X}:{:04X}", id.0, id.1);
        }
    }

    #[test]
    fn a_known_id_gets_its_name_and_the_rest_their_brand() {
        assert_eq!(display_name(0x3554, 0xF527, Some("Z8D")), "Zaopin ZPW MAX (8K)");
        assert_eq!(display_name(0x3710, 0x1234, Some("Pulsar X2")), "Pulsar X2");
        assert_eq!(display_name(0x3710, 0x1234, Some("X2 Mini")), "Pulsar X2 Mini");
        assert_eq!(display_name(0x3554, 0x0001, None), "VGN/VXE mouse");
    }

    #[test]
    fn a_device_with_no_battery_channel_is_listed_with_no_data() {
        let all = [Collection { path: "zaopin".into(), vid: 0x3554, pid: 0xF527, product: "Z8D".into(), ..Default::default() }];
        let found = provider().discover(&all);
        assert_eq!(found.len(), 1);
        let e = &found[0];
        assert_eq!((e.name.as_str(), e.key.as_str(), e.hardware_id.as_str()), ("Zaopin ZPW MAX (8K)", "compx:3554:F527", "3554:F527"));
        assert_eq!((e.reading.status, e.reading.percent, e.kind), (Status::NoData, None, Kind::Mouse));
        assert!(provider().discover(&[]).is_empty());
    }
}
