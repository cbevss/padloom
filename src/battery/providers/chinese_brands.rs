// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/ChineseBrandsProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
// The report formats and the tables of models come from OpenMouse (AGPL-3.0,
// https://github.com/OpenMouse-Project/mouse-protocol). Only the formats are used, no code.

//! Chinese brands that each have a protocol of their own, with one question (or none) for each
//! reading. The formats, with the OpenMouse source of each:
//!
//! - AJAZZ NJ07/NJ08 (A8A4/A8A5): output report 0xF0, `30 01`; the reply that starts with 30
//!   has `[7]` percentage and `[8]` charging. (src/ajazz, src/drivers/ajazz/hid.ts)
//! - K-Snake X11 / Noir M2-NEX (A8A4/A8A5:2255): output report 0, `55 30 A5 0B 2E 01 01`; the
//!   reply has `[8]` percentage, `[9]` charging. (src/ksnake)
//! - Rapoo VT9 (24AE:1205/4405): no question at all, only a read of feature 0x2A on collection
//!   FF0B/0104, the percentage 8 bytes after the ID. (src/rapoo)
//! - Lamzu and relatives (373E, 37B0, WLmouse 36A7, G-Wolves "xvi-new"): 64-byte feature 0,
//!   `00 00 <target> 02 00 83`; the reply (status A1, page 00, command 83) has `[6]` charging
//!   and `[7]` percentage. Pending or busy (A0/A3): read again, without asking again.
//!   (src/compx/codec.ts, the lamzu and wlmouse drivers, gwolves/xvi-new-hid.ts)
//! - G-Wolves "xvi" (33E4): 64-byte feature 0, `00 02 8F <wireless>`; the reply is
//!   `A1 .. 8F ..` with `[4]` charging, `[5]` percentage. (drivers/gwolves/xvi-hid.ts)
//! - GearHub-V5 (3151:402D, Attack Shark R2, Lingbao M5 Pro): 64-byte feature 0, `F7`; the
//!   receiver answers `[0]` ready, `[1]` keyboard percentage, `[2]` mouse percentage, and
//!   `[3]`/`[4]` are 0 when the keyboard/mouse is on. (src/gearhub)
//! - Bytech (372E:1014/1015): feature 3, `[sum] 50 00 02 4F 81`; the reply with `[3]` = 02 has
//!   the percentage in `[5]` (E4 = full). (src/bytech)
//! - Realtek 8K, the Motospeed X6 (0BDA:FFE0) and Keychron mice (3434): output report B3,
//!   `06`; the reply `B4 06 ..` has the percentage in `[19]` (bit 7 = charging).
//!   (src/motospeed, src/keychron, drivers/keychron/mouse-8k-hid.ts)
//!
//! Joule's author owns none of these devices: its testers are the ones who confirm them.

use crate::battery::hid::{self, Collection};
use crate::battery::known;
use crate::battery::{Entry, Kind, Origin, Reading, Standalone};
use std::time::Duration;

const VID_AJAZZ_USB: u16 = 0xA8A4;
const VID_AJAZZ_DONGLE: u16 = 0xA8A5;
const VID_RAPOO: u16 = 0x24AE;
const VID_GEARHUB: u16 = 0x3151;
const VID_BYTECH: u16 = 0x372E;
const VID_MOTOSPEED: u16 = 0x0BDA;
const VID_KEYCHRON: u16 = 0x3434;
const VID_GWOLVES: u16 = 0x33E4;
const PID_KSNAKE: u16 = 0x2255;
const PID_GEARHUB_DONGLE: u16 = 0x402D;
const PID_MOTOSPEED_DONGLE: u16 = 0xFFE0;
const PID_BYTECH_WIRELESS: u16 = 0x1014;
const PID_BYTECH_WIRED: u16 = 0x1015;
const PID_RAPOO_VT9_WIRED: u16 = 0x4405;
const ASK_TIMEOUT: Duration = Duration::from_millis(800);

const AJAZZ: &[(u16, &str)] = &[
    (0x2157, "AJAZZ NJ07"),
    (0x2158, "AJAZZ NJ08"),
    (0x2167, "AJAZZ NJ07 MC"),
    (0x2168, "AJAZZ NJ08 MC"),
    (0x2177, "AJAZZ NJ07 MC PRO"),
    (0x2178, "AJAZZ NJ08 MC PRO"),
];

const RAPOO_VT9: &[(u16, &str)] = &[(0x1205, "Rapoo VT9 Pro"), (0x4405, "Rapoo VT9 Pro")];

/// Name, whether it is wireless, and the target byte of the question (OpenMouse's, by product).
/// The WLmouse Beast X 4K (36A7:A887) speaks another protocol and is left out. The G-Wolves
/// here are the "xvi-new" ones, which take the same question as Lamzu.
const LAMZU: &[((u16, u16), &str, bool, u8)] = &[
    ((0x373E, 0x0098), "RAWM Leviathan V4 GT", false, 0x02),
    ((0x373E, 0x0099), "RAWM Leviathan V4 GT", true, 0x02),
    ((0x373E, 0x001C), "Lamzu Maya X", false, 0x02),
    ((0x373E, 0x001D), "Lamzu Maya X", true, 0x02),
    ((0x373E, 0x001E), "Lamzu Maya X", true, 0x02),
    ((0x373E, 0x006A), "CRDRAKO KO-ONE", false, 0x00),
    ((0x373E, 0x006B), "CRDRAKO KO-ONE", true, 0x02),
    ((0x373E, 0x0032), "LunaFury LUNA33", false, 0x00),
    ((0x373E, 0x0033), "LunaFury LUNA33", true, 0x02),
    ((0x373E, 0x0054), "LunaFury TYPE33", false, 0x00),
    ((0x373E, 0x0084), "LunaFury TYPE33", true, 0x02),
    ((0x373E, 0x0046), "Attack Shark R5 Ultra", false, 0x02),
    ((0x373E, 0x0047), "Attack Shark R5 Ultra", true, 0x02),
    ((0x373E, 0x0021), "Attack Shark R6", false, 0x02),
    ((0x373E, 0x0022), "Attack Shark R6", true, 0x02),
    ((0x373E, 0x003A), "Attack Shark R8", false, 0x02),
    ((0x373E, 0x003B), "Attack Shark R8", true, 0x02),
    ((0x373E, 0x0066), "Vancer Akitsu Medium 3950", false, 0x02),
    ((0x373E, 0x0067), "Vancer Akitsu Medium 3950", true, 0x02),
    ((0x37B0, 0x0001), "Lamzu Aurora 8K Receiver", true, 0x02),
    ((0x37B0, 0x0003), "Lamzu Aurora 1K Receiver", true, 0x02),
    ((0x37B0, 0x0009), "Lamzu Inca 8K", false, 0x02),
    ((0x37B0, 0x000F), "Lamzu Inca 8K", true, 0x02),
    ((0x37B0, 0x0010), "Lamzu Inca 8K", true, 0x02),
    ((0x37B0, 0x0007), "Lamzu Paro Aurora", false, 0x02),
    ((0x37B0, 0x000D), "Lamzu Paro Aurora", true, 0x02),
    ((0x37B0, 0x000E), "Lamzu Paro Aurora", true, 0x02),
    ((0x36A7, 0xA860), "WLmouse Beast G", true, 0x02),
    ((0x36A7, 0xA861), "WLmouse Beast G", false, 0x02),
    ((0x36A7, 0xA863), "WLmouse Huan", true, 0x02),
    ((0x36A7, 0xA864), "WLmouse Huan", false, 0x02),
    ((0x36A7, 0xA866), "WLmouse Beast Miao", true, 0x02),
    ((0x36A7, 0xA867), "WLmouse Beast Miao", false, 0x02),
    ((0x36A7, 0xA868), "WLmouse Beast Mini Pro", true, 0x02),
    ((0x36A7, 0xA869), "WLmouse Beast Mini Pro", false, 0x02),
    ((0x36A7, 0xA870), "WLmouse Beast X Pro", true, 0x02),
    ((0x36A7, 0xA871), "WLmouse Beast X Pro", false, 0x02),
    ((0x36A7, 0xA872), "WLmouse Strider", true, 0x02),
    ((0x36A7, 0xA873), "WLmouse Strider", false, 0x02),
    ((0x36A7, 0xA874), "WLmouse Ying", true, 0x02),
    ((0x36A7, 0xA875), "WLmouse Ying", false, 0x02),
    ((0x36A7, 0xA878), "WLmouse Sword X", true, 0x02),
    ((0x36A7, 0xA879), "WLmouse Sword X", false, 0x02),
    ((0x36A7, 0xA880), "WLmouse Beast Max", true, 0x02),
    ((0x36A7, 0xA881), "WLmouse Beast Max", false, 0x02),
    ((0x36A7, 0xA882), "WLmouse (1K receiver)", true, 0x02),
    ((0x36A7, 0xA883), "WLmouse Beast X", true, 0x02),
    ((0x36A7, 0xA884), "WLmouse Beast X", false, 0x02),
    ((0x36A7, 0xA885), "WLmouse Beast Mini", true, 0x02),
    ((0x36A7, 0xA886), "WLmouse Beast Mini", false, 0x02),
    ((0x33E4, 0x3808), "G-Wolves HTM Plus", false, 0x02),
    ((0x33E4, 0x3817), "G-Wolves HTM Plus", true, 0x02),
    ((0x33E4, 0x6808), "G-Wolves HSK Pro 2.0", false, 0x02),
    ((0x33E4, 0x6817), "G-Wolves HSK Pro 2.0", true, 0x02),
    ((0x33E4, 0x5608), "G-Wolves HTXU", false, 0x02),
    ((0x33E4, 0x5617), "G-Wolves HTXU", true, 0x02),
    ((0x33E4, 0x3608), "G-Wolves Fenrir Pro", false, 0x02),
    ((0x33E4, 0x3617), "G-Wolves Fenrir Pro", true, 0x02),
];

/// G-Wolves "xvi" (the older 64-byte protocol): name, and whether it is wireless.
const GWOLVES_XVI: &[(u16, &str, bool)] = &[
    (0x3908, "VUK", false),
    (0x3917, "VUK", true),
    (0x7904, "HT-S2", false),
    (0x7913, "HT-S2", true),
    (0x3708, "Fenir Max", false),
    (0x3717, "Fenir Max", true),
    (0x5308, "HTS Ultra", false),
    (0x5317, "HTS Ultra", true),
    (0x7704, "HTR", false),
    (0x7713, "HTR", true),
    (0x3508, "Fenrir", false),
    (0x3517, "Fenrir", true),
    (0x7908, "HT-S2 Pro", false),
    (0x7917, "HT-S2 Pro", true),
    (0x5808, "HSK Pro", false),
    (0x5817, "HSK Pro", true),
    (0x2708, "HTX Mini", false),
    (0x2717, "HTX Mini", true),
    (0x7204, "HSK Lite", false),
    (0x7203, "HSK Lite", true),
    (0x5807, "HSK Pro", true),
    (0x5407, "HTS Plus", true),
    (0x5707, "HTX", true),
    (0x5907, "HSK Plus", true),
    (0x5408, "HTS Plus", false),
    (0x5417, "HTS Plus", true),
    (0x5708, "HTX", false),
    (0x5717, "HTX", true),
    (0x5908, "HSK Plus", false),
    (0x5917, "HSK Plus", true),
    (0x7708, "HTR Pro", false),
    (0x7717, "HTR Pro", true),
    (0x5804, "HSK Pro ACE", false),
    (0x5803, "HSK Pro ACE", true),
    (0x5404, "HTS Plus ACE", false),
    (0x5403, "HTS Plus ACE", true),
    (0x5704, "HTX ACE", false),
    (0x5703, "HTX ACE", true),
    (0x5904, "HSK Plus ACE", false),
    (0x5903, "HSK Plus ACE", true),
];

/// Keychron mice and receivers (the Keychron Launcher's list, through OpenMouse).
const KEYCHRON: &[(u16, &str)] = &[
    (0xD033, "Keychron M3"),
    (0xD035, "Keychron M1"),
    (0xD036, "Keychron M3 Mini"),
    (0xD03B, "Keychron M2"),
    (0xD03D, "Keychron M2 Mini"),
    (0xD03F, "Keychron M6"),
    (0xD043, "Keychron M4"),
    (0xD044, "Keychron M7"),
    (0xD048, "Keychron M5 8K"),
    (0xD049, "Keychron M6 8K"),
    (0xD04A, "Keychron M3 KM"),
    (0xD04C, "Keychron M3 Combo"),
    (0xD04D, "Keychron M2 Mini Combo"),
    (0xD04E, "Keychron M3 Combo"),
    (0xD04F, "Keychron M3 Mini"),
    (0xD050, "Keychron M3 8K"),
    (0xD051, "Keychron M3 Mini 8K"),
    (0xD052, "Keychron M2 8K"),
    (0xD053, "Keychron M4 8K"),
    (0xD054, "Keychron M1 8K"),
    (0xD055, "Keychron M2 Mini 8K"),
    (0xD056, "Keychron M7 8K"),
    (0xD058, "Keychron BM22"),
    (0xD059, "Keychron M1"),
    (0xD060, "Keychron M6"),
    (0xD061, "Keychron BM24"),
    (0xD062, "Keychron BM25"),
    (0xD063, "Keychron BM26"),
    (0xD064, "Keychron M6"),
    (0xD067, "Keychron M6 SE"),
    (0xD068, "Keychron M5"),
    (0xD069, "Keychron M7"),
    (0xD06B, "Keychron LM7"),
    (0xD06C, "Keychron LM7 Ultra"),
    (0xD06D, "Keychron G4"),
    (0xD06E, "Keychron G3"),
    (0xD06F, "Keychron G5"),
    (0xD070, "Keychron BM27"),
    (0xD073, "Keychron M5 SE"),
    (0xD074, "Keychron G3 HE"),
    (0xD075, "Keychron M8"),
    (0xD076, "Keychron M3 V2"),
    (0xD079, "Keychron BM28"),
    (0xD080, "Keychron G4 HE"),
    (0xD082, "Keychron BM28 8K"),
    (0xD083, "Keychron G3 HE"),
    (0xD084, "Keychron T1 HE"),
    (0xD086, "Keychron G6 HE 8K"),
    (0xD087, "Keychron G5 HE"),
    (0xD08A, "Keychron M6 HE 8K"),
    (0xD08C, "Keychron G10 HE"),
    (0xD091, "Keychron M8 HE"),
    (0xD092, "Keychron G9 HE 8K"),
    (0xD09D, "Keychron G6 HE 8K"),
    (0xD0A2, "Keychron G6 HE 8K"),
    (0xD0A3, "Keychron G3 HE"),
    (0xD085, "JamesDonkey RSR7 Ultra+"),
    (0xD024, "CANDYSIGN Link (receiver)"),
    (0xD026, "Keychron Link-KM (receiver)"),
    (0xD027, "Keychron (receiver)"),
    (0xD028, "Keychron Ultra-Link 8K (receiver)"),
    (0xD029, "Keychron Link-KM Type C (receiver)"),
    (0xD030, "Keychron Link Type A (receiver)"),
    (0xD031, "Keychron Link Type C (receiver)"),
    (0xD05A, "Keychron TurboLink 8K (receiver)"),
];

fn by_pid(table: &[(u16, &'static str)], pid: u16) -> Option<&'static str> {
    table.iter().find(|(p, _)| *p == pid).map(|(_, name)| *name)
}

fn lamzu(vid: u16, pid: u16) -> Option<(&'static str, bool, u8)> {
    LAMZU.iter().find(|m| m.0 == (vid, pid)).map(|m| (m.1, m.2, m.3))
}

fn gwolves_xvi(pid: u16) -> Option<(&'static str, bool)> {
    GWOLVES_XVI.iter().find(|m| m.0 == pid).map(|m| (m.1, m.2))
}

pub(super) fn handles(vid: u16, pid: u16) -> bool {
    match vid {
        VID_AJAZZ_USB | VID_AJAZZ_DONGLE => by_pid(AJAZZ, pid).is_some() || pid == PID_KSNAKE,
        VID_RAPOO => by_pid(RAPOO_VT9, pid).is_some(),
        VID_GEARHUB => pid == PID_GEARHUB_DONGLE,
        VID_BYTECH => pid == PID_BYTECH_WIRELESS || pid == PID_BYTECH_WIRED,
        VID_MOTOSPEED => pid == PID_MOTOSPEED_DONGLE,
        VID_KEYCHRON => by_pid(KEYCHRON, pid).is_some(),
        VID_GWOLVES => gwolves_xvi(pid).is_some() || lamzu(vid, pid).is_some(),
        _ => lamzu(vid, pid).is_some(),
    }
}

// ---- What a reading can say ----

/// A value that makes no sense never becomes 100%. Compx says the same.
pub(super) fn out_of_range() -> Reading {
    Reading::no_data("the device sent an out-of-range value")
}

fn no_channel() -> Reading {
    Reading::no_data("couldn't find this mouse's battery channel")
}

fn not_open() -> Reading {
    Reading::no_data("the battery channel didn't open")
}

fn asleep() -> Reading {
    Reading::no_data("the mouse didn't answer; it may be asleep, move it and refresh")
}

fn no_battery() -> Reading {
    Reading::no_data("the mouse didn't report its battery")
}

fn level(percent: u8, charging: bool) -> Reading {
    Reading::percentage(percent as i32).charge(if charging { "charging" } else { "" })
}

/// A byte of a reply, or 0 past its end.
fn at(r: &[u8], i: usize) -> u8 {
    r.get(i).copied().unwrap_or(0)
}

/// A reply without its report ID.
fn body(r: &[u8]) -> &[u8] {
    r.get(1..).unwrap_or(&[])
}

/// The collection with a feature report of the right length; a vendor one first.
fn feature_channel<'a>(cols: &[&'a Collection], feature_len: usize) -> Option<&'a Collection> {
    let fits = cols.iter().copied().filter(|c| c.feature_len == feature_len);
    fits.clone().find(|c| c.usage_page >= 0xFF00).or_else(|| fits.clone().next())
}

// ---- AJAZZ ----

fn read_ajazz(cols: &[&Collection]) -> Reading {
    let Some(target) = cols.iter().copied().find(|c| c.usage_page == 0xFF01 && c.usage == 0x0010 && c.output_len >= 3 && c.input_len > 9) else {
        return no_channel();
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return not_open();
    };
    match session.ask(target, &[0xF0, 0x30, 0x01], &|r: &[u8]| r.len() > 9 && r[1] == 0x30, ASK_TIMEOUT) {
        Some(reply) => parse_ajazz(body(&reply)),
        None => Reading::no_data("the mouse didn't answer; move it and refresh"),
    }
}

/// The reply without its report ID: `[0]` = 30, `[7]` percentage, `[8]` charging.
pub(crate) fn parse_ajazz(d: &[u8]) -> Reading {
    if d.len() < 9 {
        return Reading::no_data("reply too short");
    }
    if d[7] > 100 {
        return out_of_range();
    }
    level(d[7], d[8] != 0)
}

// ---- K-Snake X11 / Noir M2-NEX ----

pub(crate) const KSNAKE_REQUEST: [u8; 7] = [0x55, 0x30, 0xA5, 0x0B, 0x2E, 0x01, 0x01];

fn read_ksnake(cols: &[&Collection]) -> Reading {
    let Some(target) = cols.iter().copied().find(|c| c.usage_page == 0xFF01 && c.usage == 0x0010 && c.output_len == 65 && c.input_len > 10) else {
        return no_channel();
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return not_open();
    };
    let mut wire = [0u8; 65];
    wire[1..8].copy_from_slice(&KSNAKE_REQUEST);
    // OpenMouse takes the first report that arrives. Joule asks for the command 30 echoed in
    // byte 1 of the reply: a guess, not checked on a real mouse.
    match session.ask(target, &wire, &|r: &[u8]| r.len() > 10 && r[2] == 0x30, ASK_TIMEOUT) {
        Some(reply) => parse_ksnake(body(&reply)).unwrap_or_else(no_battery),
        None => asleep(),
    }
}

/// The reply without its report ID: `[8]` percentage, `[9]` charging.
pub(crate) fn parse_ksnake(d: &[u8]) -> Option<Reading> {
    if d.len() < 10 || d[8] > 100 {
        return None;
    }
    Some(level(d[8], d[9] != 0))
}

// ---- Rapoo VT9 ----

fn read_rapoo(cols: &[&Collection]) -> Reading {
    let Some(target) = cols.iter().copied().find(|c| c.usage_page == 0xFF0B && c.usage == 0x0104 && c.feature_len > 9) else {
        return no_channel();
    };
    hid::read_feature(target, 0x2A).and_then(|report| parse_rapoo(&report)).unwrap_or_else(no_battery)
}

/// Feature 0x2A with its ID in byte 0: the percentage in byte 9 (8 after the ID).
pub(crate) fn parse_rapoo(r: &[u8]) -> Option<Reading> {
    let offset = if r.first() == Some(&0x2A) { 1 } else { 0 };
    if r.len() < offset + 9 {
        return None;
    }
    let percent = r[offset + 8];
    (percent <= 100).then(|| Reading::percentage(percent as i32))
}

// ---- Lamzu, WLmouse, G-Wolves xvi-new ----

fn read_lamzu(cols: &[&Collection], target: u8) -> Reading {
    let Some(col) = feature_channel(cols, 65) else {
        return no_channel();
    };
    let mut wire = [0u8; 65];
    wire[1..].copy_from_slice(&lamzu_request(target));
    // Pending (A0) or busy (A3): read again, without asking again. WLmouse sometimes gives the
    // frame back shifted by one byte, so both places are looked at.
    let busy = |r: &[u8]| matches!(at(r, 1), 0xA0 | 0xA3) || matches!(at(r, 2), 0xA0 | 0xA3);
    match hid::feature(col, &wire, Duration::from_millis(100), &busy, 8) {
        Some(reply) => parse_lamzu(body(&reply)).unwrap_or_else(no_battery),
        None => asleep(),
    }
}

pub(crate) fn lamzu_request(target: u8) -> [u8; 64] {
    let mut p = [0u8; 64];
    p[2] = target;
    p[3] = 0x02;
    p[4] = 0x00;
    p[5] = 0x83;
    p
}

/// The packet without its report ID: `[0]` A1 ok, `[4]` page 00, `[5]` command 83, `[6]`
/// charging, `[7]` percentage. The frame shifted by one byte (WLmouse) is taken too.
pub(crate) fn parse_lamzu(d: &[u8]) -> Option<Reading> {
    for o in [0usize, 1] {
        if d.len() < o + 8 || d[o] != 0xA1 || d[o + 4] != 0x00 || d[o + 5] != 0x83 || d[o + 7] > 100 {
            continue;
        }
        return Some(level(d[o + 7], d[o + 6] == 0x01));
    }
    None
}

// ---- G-Wolves xvi ----

/// Report ID 0, then the 64-byte packet.
pub(crate) fn gwolves_xvi_request(wireless: bool) -> [u8; 65] {
    let mut wire = [0u8; 65];
    wire[2] = 0x02;
    wire[3] = 0x8F;
    wire[4] = wireless as u8;
    wire
}

fn read_gwolves_xvi(cols: &[&Collection], wireless: bool) -> Reading {
    let Some(col) = feature_channel(cols, 65) else {
        return no_channel();
    };
    // Busy until it echoes the 8F with a final status (A1 ok, 02 asleep).
    let busy = |r: &[u8]| at(r, 3) != 0x8F || !matches!(at(r, 1), 0xA1 | 0x02);
    match hid::feature(col, &gwolves_xvi_request(wireless), Duration::from_millis(60), &busy, 10) {
        Some(reply) if at(&reply, 1) != 0x02 => parse_gwolves_xvi(body(&reply)).unwrap_or_else(no_battery),
        _ => asleep(),
    }
}

/// The packet without its report ID: `[0]` A1, `[2]` 8F, `[4]` charging, `[5]` percentage.
pub(crate) fn parse_gwolves_xvi(d: &[u8]) -> Option<Reading> {
    if d.len() < 6 || d[0] != 0xA1 || d[2] != 0x8F || d[5] > 100 {
        return None;
    }
    Some(level(d[5], d[4] == 0x01))
}

// ---- GearHub-V5 (receiver 3151:402D) ----

/// One device found behind an ID: the GearHub receiver can carry a mouse and a keyboard.
struct Found {
    name: String,
    wired: bool,
    reading: Reading,
    kind: Kind,
}

fn mouse(name: &str, wired: bool, reading: Reading) -> Vec<Found> {
    vec![Found { name: name.to_string(), wired, reading, kind: Kind::Mouse }]
}

fn read_gearhub(cols: &[&Collection], product: &str) -> Vec<Found> {
    let mouse_name = if product.trim().is_empty() { "GearHub mouse" } else { product };
    // GearHub-V5 has its unnumbered 64-byte feature report on the vendor control collection
    // FFFF/0002. Other collections of the same length on the shared 3151 receiver won't do.
    let Some(col) = cols.iter().copied().find(|c| c.usage_page == 0xFFFF && c.usage == 0x0002 && c.feature_len == 65) else {
        return mouse(mouse_name, false, no_channel());
    };
    let mut wire = [0u8; 65];
    wire[1] = 0xF7;
    // F7 gives the receiver's status directly. "Ready" ([0]) is a relay flag for later mouse
    // commands; the battery fields don't depend on it.
    let busy = |r: &[u8]| !is_gearhub_status(body(r));
    let Some(reply) = hid::feature(col, &wire, Duration::from_millis(30), &busy, 4) else {
        return mouse(mouse_name, false, Reading::no_data("the receiver didn't answer"));
    };
    let (mouse_level, keyboard_level) = parse_gearhub(body(&reply));
    let mut found = Vec::new();
    if let Some(reading) = mouse_level {
        found.push(Found { name: mouse_name.to_string(), wired: false, reading, kind: Kind::Mouse });
    }
    if let Some(reading) = keyboard_level {
        found.push(Found { name: "Keyboard (GearHub receiver)".to_string(), wired: false, reading, kind: Kind::Keyboard });
    }
    if found.is_empty() {
        return mouse(mouse_name, false, Reading::disconnected().detail("the receiver says the mouse is off"));
    }
    found
}

/// The reply without its ID: `[1]` keyboard percentage, `[2]` mouse percentage, `[3]`/`[4]` are
/// 0 when the keyboard/mouse is on. Gives the mouse's reading, then the keyboard's.
pub(crate) fn parse_gearhub(d: &[u8]) -> (Option<Reading>, Option<Reading>) {
    if !is_gearhub_status(d) {
        return (None, None);
    }
    let on = |off: u8, percent: u8| (off == 0 && (1..=100).contains(&percent)).then(|| Reading::percentage(percent as i32));
    (on(d[4], d[2]), on(d[3], d[1]))
}

/// Checks the F7 frame, so that 64 zeros are not taken for a real state.
pub(crate) fn is_gearhub_status(d: &[u8]) -> bool {
    d.len() >= 6 && d[0] <= 1 && d[1] <= 100 && d[2] <= 100 && d[3] <= 1 && d[4] <= 1 && d[5] <= 1 && d[..6].iter().any(|b| *b != 0)
}

// ---- Bytech ----

pub(crate) fn bytech_request() -> [u8; 64] {
    let mut wire = [0u8; 64];
    wire[0] = 0x03; // The report ID.
    wire[2..7].copy_from_slice(&[0x50, 0x00, 0x02, 0x4F, 0x81]);
    wire[1] = wire[2..].iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    wire
}

fn read_bytech(cols: &[&Collection], wired: bool) -> Reading {
    let fits = cols.iter().copied().filter(|c| c.feature_len == 64);
    let Some(col) = fits.clone().find(|c| (c.usage_page, c.usage) == (0xFF00, 0x0001)).or_else(|| fits.clone().next()) else {
        return no_channel();
    };
    // The right reply echoes 02 in byte 3 of the packet; anything else: read again.
    let busy = |r: &[u8]| at(r, 4) != 0x02;
    match hid::feature(col, &bytech_request(), Duration::from_millis(40), &busy, 5) {
        Some(reply) => parse_bytech(body(&reply), wired).unwrap_or_else(no_battery),
        None => asleep(),
    }
}

/// The packet without its ID: `[5]` percentage (E4 = full).
pub(crate) fn parse_bytech(d: &[u8], wired: bool) -> Option<Reading> {
    let percent = match *d.get(5)? {
        p @ 0..=100 => p,
        0xE4 => 100,
        _ => return None,
    };
    Some(level(percent, wired))
}

// ---- Realtek 8K: Motospeed X6, Keychron ----

fn read_realtek_8k(cols: &[&Collection]) -> Reading {
    let Some(target) = cols.iter().copied().find(|c| c.usage_page == 0xFFC1 && c.usage == 0x0001 && c.output_len >= 61 && c.input_len > 20) else {
        return no_channel();
    };
    let Some(mut session) = hid::Request::open(&[target]) else {
        return not_open();
    };
    let mut wire = vec![0u8; target.output_len];
    wire[0] = 0xB3;
    wire[1] = 0x06;
    match session.ask(target, &wire, &|r: &[u8]| r.len() > 20 && r[0] == 0xB4 && r[1] == 0x06, ASK_TIMEOUT) {
        Some(reply) => parse_realtek_8k(body(&reply)).unwrap_or_else(no_battery),
        None => asleep(),
    }
}

/// The status without its ID (B4): `[0]` = 06, `[19]` percentage with bit 7 = charging.
pub(crate) fn parse_realtek_8k(d: &[u8]) -> Option<Reading> {
    if d.len() < 20 {
        return None;
    }
    let percent = d[19] & 0x7F;
    if d[0] != 0x06 || percent > 100 {
        return None;
    }
    Some(level(percent, d[19] & 0x80 != 0))
}

// ---- The provider ----

/// Reads whatever sits behind one vendor and product ID.
fn read(vid: u16, pid: u16, cols: &[&Collection]) -> Vec<Found> {
    let product = cols.iter().map(|c| c.product.as_str()).find(|p| !p.trim().is_empty()).unwrap_or("");
    let ajazz_vid = vid == VID_AJAZZ_USB || vid == VID_AJAZZ_DONGLE;
    if ajazz_vid && pid == PID_KSNAKE {
        let name = if product.to_uppercase().contains("M2-NEX") { "Noir Gear M2-NEX" } else { "K-Snake X11" };
        return mouse(name, vid == VID_AJAZZ_USB, read_ksnake(cols));
    }
    if ajazz_vid {
        return by_pid(AJAZZ, pid).map_or_else(Vec::new, |name| mouse(name, vid == VID_AJAZZ_USB, read_ajazz(cols)));
    }
    if vid == VID_RAPOO {
        return by_pid(RAPOO_VT9, pid).map_or_else(Vec::new, |name| mouse(name, pid == PID_RAPOO_VT9_WIRED, read_rapoo(cols)));
    }
    if vid == VID_GEARHUB {
        return read_gearhub(cols, product);
    }
    if vid == VID_BYTECH {
        let wired = pid != PID_BYTECH_WIRELESS;
        return mouse(if product.trim().is_empty() { "Bytech mouse" } else { product }, wired, read_bytech(cols, wired));
    }
    if vid == VID_MOTOSPEED {
        return mouse("Motospeed X6", false, read_realtek_8k(cols));
    }
    if vid == VID_KEYCHRON {
        return by_pid(KEYCHRON, pid).map_or_else(Vec::new, |name| mouse(name, false, read_realtek_8k(cols)));
    }
    if vid == VID_GWOLVES {
        if let Some((name, wireless)) = gwolves_xvi(pid) {
            return mouse(&format!("G-Wolves {name}"), !wireless, read_gwolves_xvi(cols, wireless));
        }
    }
    match lamzu(vid, pid) {
        Some((name, wireless, target)) => mouse(name, !wireless, read_lamzu(cols, target)),
        None => Vec::new(),
    }
}

struct ChineseBrands;

pub fn provider() -> Box<dyn Standalone> {
    Box::new(ChineseBrands)
}

impl Standalone for ChineseBrands {
    fn name(&self) -> &'static str {
        "Chinese brands"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        handles(vid, pid)
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        // One group for each device, in the order they were found.
        let mut groups: Vec<((u16, u16), Vec<&Collection>)> = Vec::new();
        for c in all.iter().filter(|c| handles(c.vid, c.pid)) {
            match groups.iter_mut().find(|g| g.0 == (c.vid, c.pid)) {
                Some(g) => g.1.push(c),
                None => groups.push(((c.vid, c.pid), vec![c])),
            }
        }
        let mut entries = Vec::new();
        for ((vid, pid), cols) in groups {
            for found in read(vid, pid, &cols) {
                // The mouse keeps the plain key; a keyboard on the same receiver gets its own.
                let key = match found.kind {
                    Kind::Mouse => format!("cn:{vid:04X}:{pid:04X}"),
                    kind => format!("cn:{vid:04X}:{pid:04X}:{kind:?}"),
                };
                let mut e = Entry::new(&key, &found.name, found.reading);
                e.hardware_id = known::id(vid, pid);
                e.provider = "Chinese brands";
                e.kind = found.kind;
                e.origin = if found.wired { Origin::Cable } else { Origin::Dongle };
                entries.push(e);
            }
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Status;

    fn no_data(r: &Reading) -> bool {
        r.status == Status::NoData && r.percent.is_none()
    }

    fn charging(r: &Option<Reading>) -> bool {
        r.as_ref().is_some_and(|r| r.charge_text.as_deref() == Some("charging"))
    }

    fn percent(r: &Option<Reading>) -> Option<u8> {
        r.as_ref().and_then(|r| r.percent)
    }

    #[test]
    fn ajazz_has_the_percentage_in_byte_7_and_charging_in_byte_8() {
        let mut d = [0u8; 63];
        d[0] = 0x30;
        d[7] = 58;
        d[8] = 1;
        let r = parse_ajazz(&d);
        assert_eq!((r.percent, r.charge_text.as_deref()), (Some(58), Some("charging")));
        d[8] = 0;
        assert_eq!(parse_ajazz(&d).charge_text, None);
        // Out of range is no data, never 100%; so is a reply cut short.
        d[7] = 0xFF;
        assert!(no_data(&parse_ajazz(&d)));
        d[7] = 101;
        assert!(no_data(&parse_ajazz(&d)));
        assert!(no_data(&parse_ajazz(&d[..8])) && no_data(&parse_ajazz(&[])));
    }

    #[test]
    fn ksnake_has_the_percentage_in_byte_8_and_charging_in_byte_9() {
        let mut d = [0u8; 64];
        d[0] = 0x55;
        d[1] = 0x30;
        d[8] = 66;
        d[9] = 1;
        assert_eq!(percent(&parse_ksnake(&d)), Some(66));
        assert!(charging(&parse_ksnake(&d)));
        d[8] = 0xC8;
        assert!(parse_ksnake(&d).is_none());
        assert!(parse_ksnake(&d[..9]).is_none() && parse_ksnake(&[]).is_none());
        assert_eq!(KSNAKE_REQUEST, [0x55, 0x30, 0xA5, 0x0B, 0x2E, 0x01, 0x01]);
    }

    #[test]
    fn rapoo_vt9_has_the_percentage_eight_bytes_after_the_id() {
        let mut r = [0u8; 12];
        r[0] = 0x2A;
        r[9] = 81;
        assert_eq!(percent(&parse_rapoo(&r)), Some(81));
        r[9] = 101;
        assert!(parse_rapoo(&r).is_none());
        assert!(parse_rapoo(&r[..9]).is_none() && parse_rapoo(&[]).is_none());
    }

    #[test]
    fn lamzu_asks_00_00_target_02_00_83() {
        let q = lamzu_request(0x02);
        assert_eq!(q.len(), 64);
        assert_eq!(q[..6], [0x00, 0x00, 0x02, 0x02, 0x00, 0x83]);
        assert!(q[6..].iter().all(|b| *b == 0));
    }

    #[test]
    fn lamzu_answers_with_charging_in_byte_6_and_the_percentage_in_byte_7() {
        let mut d = [0u8; 64];
        d[0] = 0xA1;
        d[5] = 0x83;
        d[6] = 1;
        d[7] = 45;
        assert_eq!(percent(&parse_lamzu(&d)), Some(45));
        assert!(charging(&parse_lamzu(&d)));
        // WLmouse sometimes shifts the frame by one byte.
        let mut shifted = [0u8; 64];
        shifted[1..9].copy_from_slice(&[0xA1, 0, 0, 0, 0, 0x83, 0, 61]);
        assert_eq!(percent(&parse_lamzu(&shifted)), Some(61));
        assert!(!charging(&parse_lamzu(&shifted)));
        // Pending, out of range, another command, cut short: none of them is a level.
        d[0] = 0xA0;
        assert!(parse_lamzu(&d).is_none());
        d[0] = 0xA1;
        d[7] = 101;
        assert!(parse_lamzu(&d).is_none());
        d[7] = 45;
        d[5] = 0x84;
        assert!(parse_lamzu(&d).is_none());
        assert!(parse_lamzu(&[0xA1, 0, 0, 0, 0, 0x83, 0]).is_none() && parse_lamzu(&[0u8; 64]).is_none() && parse_lamzu(&[]).is_none());
    }

    #[test]
    fn gwolves_xvi_asks_00_02_8f_and_answers_in_bytes_4_and_5() {
        let q = gwolves_xvi_request(true);
        assert_eq!(q.len(), 65);
        assert_eq!(q[..5], [0x00, 0x00, 0x02, 0x8F, 0x01]);
        assert_eq!(gwolves_xvi_request(false)[4], 0x00);
        let mut d = [0u8; 64];
        d[0] = 0xA1;
        d[2] = 0x8F;
        d[4] = 1;
        d[5] = 73;
        assert_eq!(percent(&parse_gwolves_xvi(&d)), Some(73));
        assert!(charging(&parse_gwolves_xvi(&d)));
        d[5] = 0xFF;
        assert!(parse_gwolves_xvi(&d).is_none());
        d[5] = 73;
        d[0] = 0x02;
        assert!(parse_gwolves_xvi(&d).is_none() && parse_gwolves_xvi(&[0xA1, 0, 0x8F]).is_none());
    }

    #[test]
    fn the_gearhub_receiver_tells_the_mouse_and_the_keyboard_apart() {
        // A capture from OpenMouse: mouse at 45%, keyboard off.
        let (mouse, keyboard) = parse_gearhub(&[0x01, 0x00, 0x2D, 0x01, 0x00, 0x01]);
        assert_eq!((percent(&mouse), percent(&keyboard)), (Some(45), None));
        // A keyboard that is on gets its own row.
        let (mouse, keyboard) = parse_gearhub(&[0x01, 0x50, 0x2D, 0x00, 0x00, 0x01]);
        assert_eq!((percent(&mouse), percent(&keyboard)), (Some(45), Some(80)));
        // The battery counts even when the receiver isn't "ready".
        assert_eq!(percent(&parse_gearhub(&[0x00, 0x00, 0x37, 0x01, 0x00, 0x01]).0), Some(55));
        // A mouse that is off, or on with a level of 0, shows nothing.
        assert!(parse_gearhub(&[0x01, 0x00, 0x2D, 0x01, 0x01, 0x01]).0.is_none());
        assert!(parse_gearhub(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x01]).0.is_none());
    }

    #[test]
    fn gearhub_zeros_and_garbage_never_become_a_battery() {
        assert!(!is_gearhub_status(&[0u8; 64]));
        assert_eq!(parse_gearhub(&[0u8; 64]), (None, None));
        assert!(!is_gearhub_status(&[0x01, 0x65, 0x2D, 0x00, 0x00, 0x01]));
        assert!(!is_gearhub_status(&[0xFF; 64]) && !is_gearhub_status(&[0x01, 0x00, 0x2D]) && !is_gearhub_status(&[]));
        assert_eq!(parse_gearhub(&[0xFF; 64]), (None, None));
    }

    #[test]
    fn bytech_asks_with_its_sum_and_e4_means_full() {
        let q = bytech_request();
        assert_eq!(q.len(), 64);
        assert_eq!(q[..7], [0x03, 0x22, 0x50, 0x00, 0x02, 0x4F, 0x81]);
        let mut d = [0u8; 63];
        d[3] = 0x02;
        d[5] = 0xE4;
        assert_eq!(percent(&parse_bytech(&d, false)), Some(100));
        assert!(!charging(&parse_bytech(&d, false)) && charging(&parse_bytech(&d, true)));
        d[5] = 64;
        assert_eq!(percent(&parse_bytech(&d, false)), Some(64));
        // A strange value is not a level.
        d[5] = 0xC8;
        assert!(parse_bytech(&d, false).is_none() && parse_bytech(&d[..5], false).is_none());
    }

    #[test]
    fn realtek_8k_has_the_percentage_in_byte_19_with_charging_in_its_top_bit() {
        let mut d = [0u8; 63];
        d[0] = 0x06;
        d[19] = 0x80 | 55;
        assert_eq!(percent(&parse_realtek_8k(&d)), Some(55));
        assert!(charging(&parse_realtek_8k(&d)));
        d[19] = 55;
        assert!(!charging(&parse_realtek_8k(&d)));
        // Above 100 even without the charging bit, another command, cut short.
        d[19] = 0xFF;
        assert!(parse_realtek_8k(&d).is_none());
        d[19] = 55;
        d[0] = 0x05;
        assert!(parse_realtek_8k(&d).is_none() && parse_realtek_8k(&d[..19]).is_none());
    }

    #[test]
    fn it_answers_for_its_brands_and_leaves_the_others_alone() {
        assert!(handles(0xA8A5, 0x2157) && handles(0x373E, 0x0047) && handles(0x24AE, 0x1205));
        assert!(handles(0x3151, 0x402D) && handles(0x372E, 0x1014) && handles(0x372E, 0x1015) && handles(0xA8A5, 0x2255) && handles(0x0BDA, 0xFFE0));
        assert!(handles(0x3434, 0xD060) && handles(0x36A7, 0xA883) && handles(0x33E4, 0x3517) && handles(0x33E4, 0x3817));
        // The Rapoo MT760, the Beast X 4K, another Realtek device, the Beiying receiver.
        assert!(!handles(0x24AE, 0x1871) && !handles(0x36A7, 0xA887) && !handles(0x0BDA, 0xFFF1) && !handles(0x372E, 0x106C));
        assert!(!handles(0x046D, 0xC547));
    }

    #[test]
    fn no_gwolves_id_belongs_to_two_providers() {
        assert!(!(0..=0xFFFFu16).any(|pid| handles(0x33E4, pid) && super::super::compx::handles(0x33E4, pid)));
    }

    #[test]
    fn no_id_is_listed_twice() {
        let twice = |ids: Vec<u16>| ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id));
        assert!(!twice(AJAZZ.iter().map(|m| m.0).collect()));
        assert!(!twice(KEYCHRON.iter().map(|m| m.0).collect()));
        assert!(!twice(GWOLVES_XVI.iter().map(|m| m.0).collect()));
        assert!(!LAMZU.iter().enumerate().any(|(i, m)| LAMZU[..i].iter().any(|other| other.0 == m.0)));
        // Every Lamzu question goes to target 0 or 2, as in OpenMouse.
        assert!(LAMZU.iter().all(|m| m.3 == 0x00 || m.3 == 0x02));
    }

    #[test]
    fn a_device_with_no_battery_channel_is_listed_with_no_data() {
        let col = |vid: u16, pid: u16, product: &str| Collection { path: format!("test-{vid:04x}-{pid:04x}"), vid, pid, usage_page: 0x0001, usage: 0x0006, product: product.into(), ..Default::default() };
        let all = [col(0xA8A4, 0x2255, "Noir M2-NEX"), col(0xA8A5, 0x2157, ""), col(0x372E, 0x1015, ""), col(0x33E4, 0x3517, ""), col(0x373E, 0x0098, ""), col(0x3151, 0x402D, "")];
        let found = provider().discover(&all);
        let rows: Vec<(&str, &str, Origin)> = found.iter().map(|e| (e.key.as_str(), e.name.as_str(), e.origin)).collect();
        assert_eq!(
            rows,
            [
                ("cn:A8A4:2255", "Noir Gear M2-NEX", Origin::Cable),
                ("cn:A8A5:2157", "AJAZZ NJ07", Origin::Dongle),
                ("cn:372E:1015", "Bytech mouse", Origin::Cable),
                ("cn:33E4:3517", "G-Wolves Fenrir", Origin::Dongle),
                ("cn:373E:0098", "RAWM Leviathan V4 GT", Origin::Cable),
                ("cn:3151:402D", "GearHub mouse", Origin::Dongle),
            ]
        );
        assert!(found.iter().all(|e| no_data(&e.reading) && e.kind == Kind::Mouse && e.provider == "Chinese brands"));
        assert!(provider().discover(&[]).is_empty());
    }
}
