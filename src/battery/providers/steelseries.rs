// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/SteelSeriesProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.
//
// Report formats only (no code copied), as credited upstream:
//   headsets -> HeadsetControl (GPL-3.0), lib/devices/steelseries_*.hpp
//   mice     -> rivalcfg (WTFPL), rivalcfg/devices/*.py

//! SteelSeries Arctis headsets and wireless mice (vendor 1038). One question for each device
//! in a reading: the request goes to the vendor collection of the right interface, and the
//! first report that comes back on it is the answer.
//!
//! The byte positions are the ones those projects use. They read through hidapi, which drops
//! the report ID byte from the answer when the ID is 0, so it is dropped here too before
//! parsing (see [`normalize`]).
//!
//! Left out for now, as upstream: Arctis 9 and Arctis Pro Wireless.

use crate::battery::hid::{self, Collection};
use crate::battery::{known, Entry, Kind, Origin, Reading, Standalone, Status};
use std::time::Duration;

const VID: u16 = 0x1038;
const ASK_TIMEOUT: Duration = Duration::from_secs(1);

/// The reply ended before the byte the format needs.
#[derive(Debug, PartialEq)]
struct Short;

/// `Ok(None)` is a device that is off or out of reach of its base.
type Parsed = Result<Option<Reading>, Short>;
type Parser = fn(&[u8], u16) -> Parsed;

struct Spec {
    name: &'static str,
    pids: &'static [u16],
    interface: u8,
    /// 0 accepts any vendor usage page.
    usage_page: u16,
    request: &'static [u8],
    parse: Parser,
    kind: Kind,
    wired: bool,
}

const fn spec(name: &'static str, pids: &'static [u16], interface: u8, usage_page: u16, request: &'static [u8], parse: Parser, kind: Kind, wired: bool) -> Spec {
    Spec { name, pids, interface, usage_page, request, parse, kind, wired }
}

const NOVA_STATUS: &[u8] = &[0x00, 0xB0];
/// The Omni's base numbers its reports: the question is report 1, and so is the answer.
const OMNI_STATUS: &[u8] = &[0x01, 0xB0];
const AEROX_DONGLE: &[u8] = &[0x00, 0xD2];
const AEROX_CABLE: &[u8] = &[0x00, 0x92];
const RIVAL_STATUS: &[u8] = &[0x00, 0xAA, 0x01];

static SPECS: &[Spec] = &[
    // Headsets (HeadsetControl).
    spec("SteelSeries Arctis 1/7X/7P", &[0x12B3, 0x12B6, 0x12D7, 0x12D5], 3, 0xFF43, &[0x06, 0x12], arctis1, Kind::Headset, false),
    spec("SteelSeries Arctis 7/Pro", &[0x1260, 0x12AD, 0x1252, 0x1280], 5, 0xFF43, &[0x06, 0x18], arctis7, Kind::Headset, false),
    spec("SteelSeries Arctis 7+", &[0x220E, 0x2212, 0x2216, 0x2236], 3, 0xFFC0, NOVA_STATUS, arctis7_plus, Kind::Headset, false),
    spec("SteelSeries Arctis Nova 7", &[0x2202, 0x22A1, 0x227E, 0x2206, 0x2258, 0x229E, 0x22AD, 0x223A, 0x22A9, 0x227A, 0x22A4, 0x22A5, 0x220A, 0x22A7, 0x2298], 3, 0xFFC0, NOVA_STATUS, nova7, Kind::Headset, false),
    spec("SteelSeries Arctis Nova 5", &[0x2232, 0x2253], 3, 0xFFC0, NOVA_STATUS, nova5, Kind::Headset, false),
    spec("SteelSeries Arctis Nova 3P/3X Wireless", &[0x2269, 0x226D], 3, 0xFFC0, NOVA_STATUS, nova5, Kind::Headset, false),
    spec("SteelSeries Arctis GameBuds", &[0x230A], 3, 0xFFC0, NOVA_STATUS, game_buds, Kind::Headset, false),
    spec("SteelSeries Arctis Nova Pro Wireless", &[0x12E0, 0x12E5], 4, 0, &[0x06, 0xB0], nova_pro, Kind::Headset, false),
    // Not in Joule's released tables. From HeadsetControl (steelseries_arctis_nova_pro_omni.hpp)
    // and arctis-omni-linux, and checked on a real Omni.
    spec("SteelSeries Arctis Nova Pro Omni", &[0x2290], 3, 0xFFC0, OMNI_STATUS, nova_pro_omni, Kind::Headset, false),
    // Mice (rivalcfg).
    spec("SteelSeries Aerox 3 Wireless", &[0x1838, 0x1878], 3, 0, AEROX_DONGLE, aerox, Kind::Mouse, false),
    spec("SteelSeries Aerox 3 Wireless", &[0x183A, 0x187A], 3, 0, AEROX_CABLE, aerox, Kind::Mouse, true),
    spec("SteelSeries Aerox 5 Wireless", &[0x1852, 0x185C, 0x1860], 3, 0, AEROX_DONGLE, aerox, Kind::Mouse, false),
    spec("SteelSeries Aerox 5 Wireless", &[0x1854, 0x185E, 0x1862], 3, 0, AEROX_CABLE, aerox, Kind::Mouse, true),
    spec("SteelSeries Aerox 9 Wireless", &[0x1858, 0x1874], 3, 0, AEROX_DONGLE, aerox, Kind::Mouse, false),
    spec("SteelSeries Aerox 9 Wireless", &[0x185A, 0x1876], 3, 0, AEROX_CABLE, aerox, Kind::Mouse, true),
    spec("SteelSeries Prime Wireless", &[0x1840, 0x1848], 3, 0, AEROX_DONGLE, aerox, Kind::Mouse, false),
    spec("SteelSeries Prime Wireless", &[0x1842, 0x184A], 3, 0, AEROX_CABLE, aerox, Kind::Mouse, true),
    spec("SteelSeries Rival 3 Wireless", &[0x1830, 0x1872], 3, 0, RIVAL_STATUS, rival, Kind::Mouse, false),
    spec("SteelSeries Rival 650 Wireless", &[0x1726], 0, 0, RIVAL_STATUS, rival, Kind::Mouse, false),
    spec("SteelSeries Rival 650 Wireless", &[0x172B], 0, 0, RIVAL_STATUS, rival, Kind::Mouse, true),
];

fn spec_for(pid: u16) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.pids.contains(&pid))
}

pub fn provider() -> Box<dyn Standalone> {
    Box::new(SteelSeries)
}

struct SteelSeries;

impl Standalone for SteelSeries {
    fn name(&self) -> &'static str {
        "SteelSeries"
    }

    fn handles(&self, vid: u16, pid: u16) -> bool {
        vid == VID && spec_for(pid).is_some()
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        // Product IDs present, then the models they belong to, both in the order found.
        let mut pids: Vec<(u16, &'static Spec)> = Vec::new();
        for c in all.iter().filter(|c| c.vid == VID) {
            if let Some(spec) = spec_for(c.pid) {
                if !pids.iter().any(|(p, _)| *p == c.pid) {
                    pids.push((c.pid, spec));
                }
            }
        }
        let mut models: Vec<&'static str> = Vec::new();
        for (_, spec) in &pids {
            if !models.contains(&spec.name) {
                models.push(spec.name);
            }
        }
        let mut found = Vec::new();
        for model in models {
            // The same mouse on its cable and on its dongle is one row: the cable is read
            // first, and the dongle only if the cable gave nothing.
            let mut group: Vec<(u16, &'static Spec)> = pids.iter().filter(|(_, s)| s.name == model).copied().collect();
            group.sort_by_key(|(_, s)| !s.wired);
            let mut last: Option<Entry> = None;
            for (pid, spec) in group {
                let cols: Vec<&Collection> = all.iter().filter(|c| c.vid == VID && c.pid == pid).collect();
                let e = entry(spec, pid, read(spec, pid, &cols));
                let ok = e.reading.status == Status::Ok;
                last = Some(e);
                if ok {
                    break;
                }
            }
            found.extend(last);
        }
        found
    }
}

fn read(spec: &Spec, pid: u16, cols: &[&Collection]) -> Reading {
    let mi = format!("&mi_{:02}", spec.interface);
    let target = cols.iter().copied().find(|c| {
        hid::is_vendor(c) && c.output_len >= spec.request.len() && c.input_len > 0 && (spec.usage_page == 0 || c.usage_page == spec.usage_page) && c.path.to_ascii_lowercase().contains(&mi)
    });
    let Some(target) = target else {
        return Reading::no_data("couldn't find this device's battery channel");
    };
    let Some(mut request) = hid::Request::open(&[target]) else {
        return Reading::no_data("the battery channel didn't open");
    };
    // The Omni's base also sends reports of its own (volume, ChatMix): only the echo is the answer.
    let echoed = spec.request == OMNI_STATUS;
    let Some(reply) = request.ask(target, spec.request, &|r: &[u8]| r.len() >= 2 && (!echoed || r.starts_with(spec.request)), ASK_TIMEOUT) else {
        return Reading::no_data("didn't answer; turn the device on and refresh");
    };
    match (spec.parse)(normalize(spec.request, &reply), pid) {
        Ok(Some(reading)) => reading,
        Ok(None) => Reading::no_data("off or far from the base; turn it on and refresh"),
        Err(Short) => Reading::no_data("reply too short"),
    }
}

/// A request with report ID 0: the ID byte is taken off the reply, as hidapi does.
fn normalize<'a>(request: &[u8], reply: &'a [u8]) -> &'a [u8] {
    if request.first() == Some(&0x00) && reply.first() == Some(&0x00) { &reply[1..] } else { reply }
}

fn entry(spec: &Spec, pid: u16, reading: Reading) -> Entry {
    let mut e = Entry::new(&format!("steelseries:{pid:04X}"), spec.name, reading);
    e.hardware_id = known::id(VID, pid);
    e.provider = "SteelSeries";
    e.kind = spec.kind;
    e.origin = if spec.wired { Origin::Cable } else { Origin::Dongle };
    e
}

// ---- Pure parsing: bytes to a reading ----

fn at(d: &[u8], i: usize) -> Result<u8, Short> {
    d.get(i).copied().ok_or(Short)
}

/// A percentage, or no data if it is out of range. Charging is only said next to a real level.
fn pct(percent: i32, charging: bool) -> Reading {
    let r = Reading::percentage(percent);
    if charging && r.status == Status::Ok { r.charge("charging") } else { r }
}

/// Levels 0..max become 0..100. Above the maximum it goes past 100 and ends up as no data.
fn steps(level: u8, max: i32) -> i32 {
    level as i32 * 100 / max
}

fn arctis1(d: &[u8], _pid: u16) -> Parsed {
    if at(d, 2)? == 0x01 {
        return Ok(None);
    }
    Ok(Some(pct(at(d, 3)? as i32, false)))
}

/// The receiver answers 0 when the headset is off: that is no data, never 0%.
fn arctis7(d: &[u8], _pid: u16) -> Parsed {
    let level = at(d, 2)?;
    Ok((level != 0x00).then(|| pct(level as i32, false)))
}

fn arctis7_plus(d: &[u8], _pid: u16) -> Parsed {
    if at(d, 1)? == 0x01 {
        return Ok(None);
    }
    Ok(Some(pct(steps(at(d, 2)?, 4), at(d, 3)? == 0x01)))
}

/// The older Nova 7 models report five steps; the newer ones a percentage.
const NOVA7_STEPS: &[u16] = &[0x2202, 0x2206, 0x220A, 0x223A, 0x227A, 0x22A4];

fn nova7(d: &[u8], pid: u16) -> Parsed {
    let status = at(d, 3)?;
    if status == 0x00 {
        return Ok(None);
    }
    let level = at(d, 2)?;
    let percent = if NOVA7_STEPS.contains(&pid) { steps(level, 4) } else { level as i32 };
    Ok(Some(pct(percent, status == 0x01 || status == 0x02)))
}

fn nova5(d: &[u8], _pid: u16) -> Parsed {
    if at(d, 1)? == 0x02 {
        return Ok(None);
    }
    Ok(Some(pct(at(d, 3)? as i32, at(d, 4)? == 0x01)))
}

/// A bud in use (out of the case) says 3. The weaker of the two is shown.
fn game_buds(d: &[u8], _pid: u16) -> Parsed {
    let mut weakest: Option<u8> = None;
    if at(d, 3)? == 0x03 {
        weakest = Some(at(d, 5)?);
    }
    if at(d, 4)? == 0x03 {
        let right = at(d, 6)?;
        weakest = Some(weakest.map_or(right, |left| left.min(right)));
    }
    Ok(weakest.map(|level| pct(level as i32, false)))
}

fn nova_pro(d: &[u8], _pid: u16) -> Parsed {
    let status = at(d, 15)?;
    if status == 0x01 {
        return Ok(None);
    }
    Ok(Some(pct(steps(at(d, 6)?, 8), status == 0x02)))
}

/// The Omni: byte 6 is the headset's level as a percentage, byte 14 the wireless link (8 is
/// connected; 1, 2 and 4 are not) and byte 15 the charge state (1 unknown, 2 charging).
fn nova_pro_omni(d: &[u8], _pid: u16) -> Parsed {
    let (level, link, charge) = (at(d, 6)?, at(d, 14)?, at(d, 15)?);
    if level > 100 || charge == 0x01 || matches!(link, 0x01 | 0x02 | 0x04) {
        return Ok(None);
    }
    Ok(Some(pct(level as i32, charge == 0x02)))
}

/// Aerox and Prime: bit 7 of byte 1 is charging, the rest is the level in steps of 5% from 1.
/// Level 0 is the receiver answering with no level: no data with a clear reason, not "-5".
fn aerox(d: &[u8], _pid: u16) -> Parsed {
    let b = at(d, 1)?;
    let level = (b & 0x7F) as i32;
    if level == 0 {
        return Ok(Some(Reading::no_data("the mouse did not report its level")));
    }
    Ok(Some(pct((level - 1) * 5, b & 0x80 != 0)))
}

fn rival(d: &[u8], _pid: u16) -> Parsed {
    let level = at(d, 0)?;
    Ok(Some(pct(level as i32, at(d, 2)? != 0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(p: Parsed) -> Option<u8> {
        p.unwrap().and_then(|r| r.percent)
    }

    fn is_off(p: Parsed) -> bool {
        p == Ok(None)
    }

    fn is_no_data(p: Parsed) -> bool {
        p.unwrap().is_some_and(|r| r.status == Status::NoData && r.percent.is_none())
    }

    #[test]
    fn the_report_id_byte_is_dropped_only_when_it_is_zero() {
        assert_eq!(normalize(&[0x00, 0xB0], &[0x00, 0xB0, 0x01, 0x40]), &[0xB0, 0x01, 0x40]);
        assert_eq!(normalize(&[0x06, 0x18], &[0x06, 0x18, 0x50]).len(), 3);
        assert!(normalize(&[0x00, 0xB0], &[]).is_empty());
    }

    #[test]
    fn headsets_give_their_level_and_say_when_they_are_off() {
        assert_eq!(percent(arctis7(&[0x06, 0x18, 80], 0x1260)), Some(80));
        assert!(is_off(arctis7(&[0x06, 0x18, 0], 0x12AD)));
        assert!(is_off(arctis1(&[0x06, 0x12, 0x01, 50], 0x12B3)));
        assert_eq!(percent(arctis1(&[0x06, 0x12, 0x03, 50], 0x12B3)), Some(50));
        assert_eq!(percent(arctis7_plus(&[0xB0, 0x03, 0x03, 0x00], 0x220E)), Some(75));
        assert!(is_off(arctis7_plus(&[0xB0, 0x01, 0x03, 0x00], 0x220E)));
        // An old Nova 7 counts in steps, a new one in percent.
        assert_eq!(percent(nova7(&[0xB0, 0x00, 0x02, 0x03], 0x2202)), Some(50));
        assert_eq!(percent(nova7(&[0xB0, 0x00, 62, 0x03], 0x22A1)), Some(62));
        assert_eq!(nova7(&[0xB0, 0x00, 62, 0x01], 0x22A1).unwrap().unwrap().charge_text.as_deref(), Some("charging"));
        assert!(is_off(nova7(&[0xB0, 0x00, 62, 0x00], 0x22A1)));
        assert_eq!(percent(nova5(&[0xB0, 0x03, 0x00, 44, 0x00], 0x2232)), Some(44));
        assert!(is_off(nova5(&[0xB0, 0x02, 0x00, 44, 0x00], 0x2232)));
        let mut pro = [0u8; 16];
        pro[0] = 0x06;
        pro[6] = 4;
        pro[15] = 0x08;
        assert_eq!(percent(nova_pro(&pro, 0x12E0)), Some(50));
        pro[15] = 0x01;
        assert!(is_off(nova_pro(&pro, 0x12E0)));
    }

    #[test]
    fn game_buds_show_the_weaker_bud_and_nothing_in_the_case() {
        assert_eq!(percent(game_buds(&[0xB0, 0, 0, 0x03, 0x03, 70, 40], 0x230A)), Some(40));
        assert_eq!(percent(game_buds(&[0xB0, 0, 0, 0x03, 0x02, 70, 40], 0x230A)), Some(70));
        assert!(is_off(game_buds(&[0xB0, 0, 0, 0x02, 0x02, 70, 40], 0x230A)));
    }

    #[test]
    fn the_omni_gives_a_percentage_and_nothing_when_the_headset_is_off() {
        // A real answer, headset on: 48%.
        let on = [0x01, 0xB0, 0, 0, 0x04, 0x01, 0x30, 0x3C, 0x08, 0x01, 0, 0x0A, 0x05, 0, 0x08, 0x08, 0x03];
        assert_eq!(percent(nova_pro_omni(&on, 0x2290)), Some(48));
        let mut charging = on;
        charging[15] = 0x02;
        assert_eq!(nova_pro_omni(&charging, 0x2290).unwrap().unwrap().charge_text.as_deref(), Some("charging"));
        let mut off = on;
        off[14] = 0x02;
        assert!(is_off(nova_pro_omni(&off, 0x2290)));
        let mut no_level = on;
        no_level[6] = 0xFF;
        assert!(is_off(nova_pro_omni(&no_level, 0x2290)));
        assert!(nova_pro_omni(&on[..10], 0x2290).is_err());
    }

    #[test]
    fn mice_give_their_level_and_charging() {
        assert_eq!(percent(aerox(&[0xD2, 15], 0x1838)), Some(70));
        assert_eq!(aerox(&[0xD2, 0x80 | 15], 0x1838).unwrap().unwrap().charge_text.as_deref(), Some("charging"));
        assert_eq!(percent(rival(&[90, 0, 1], 0x1830)), Some(90));
        assert_eq!(rival(&[90, 0, 1], 0x1830).unwrap().unwrap().charge_text.as_deref(), Some("charging"));
    }

    #[test]
    fn a_level_that_makes_no_sense_is_no_data_never_a_number() {
        // Aerox level 0: no data, and the reason doesn't talk about "-5".
        let zero = aerox(&[0xD2, 0], 0x1838).unwrap().unwrap();
        assert_eq!((zero.status, zero.percent), (Status::NoData, None));
        assert!(zero.detail.is_some_and(|d| !d.contains("-5")));
        assert!(is_no_data(aerox(&[0xD2, 22], 0x1838)));
        assert!(is_no_data(rival(&[255, 0, 0], 0x1830)));
        assert!(is_no_data(arctis7(&[0x06, 0x18, 200], 0x1260)));
        // Five steps out of four is not 125%, and it is not charging either.
        let over = arctis7_plus(&[0xB0, 0x03, 0x05, 0x01], 0x220E).unwrap().unwrap();
        assert_eq!((over.status, over.percent, over.charge_text), (Status::NoData, None, None));
    }

    #[test]
    fn a_reply_that_is_too_short_is_told_apart_from_a_device_that_is_off() {
        assert_eq!(arctis1(&[0x06, 0x12], 0x12B3), Err(Short));
        assert_eq!(arctis1(&[0x06, 0x12, 0x03], 0x12B3), Err(Short));
        assert_eq!(nova_pro(&[0x06, 0xB0, 0, 0, 0, 0, 4], 0x12E0), Err(Short));
        assert_eq!(game_buds(&[0xB0, 0, 0, 0x03, 0x03], 0x230A), Err(Short));
        assert_eq!(aerox(&[0xD2], 0x1838), Err(Short));
        assert_eq!(rival(&[], 0x1830), Err(Short));
    }

    #[test]
    fn only_known_steelseries_devices_are_handled() {
        let p = provider();
        assert!(p.handles(0x1038, 0x12E0) && p.handles(0x1038, 0x172B));
        assert!(!p.handles(0x1038, 0x0001) && !p.handles(0x1039, 0x12E0));
        // No product ID sits in two rows of the table.
        let mut seen = std::collections::HashSet::new();
        assert!(SPECS.iter().flat_map(|s| s.pids).all(|pid| seen.insert(*pid)));
    }

    #[test]
    fn nothing_connected_gives_no_devices() {
        let other = Collection { vid: 0x1038, pid: 0x0001, usage_page: 0xFFC0, ..Default::default() };
        assert!(provider().discover(&[]).is_empty() && provider().discover(&[other]).is_empty());
    }
}
