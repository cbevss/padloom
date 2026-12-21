// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Core/Known.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! What is known about particular devices by their USB IDs: names, kinds, and the ones with no
//! way to read a battery at all.

use super::{Kind, Origin};

pub fn id(vid: u16, pid: u16) -> String {
    format!("{vid:04X}:{pid:04X}")
}

const NAMES: &[((u16, u16), &str)] = &[
    ((0x1D57, 0xFA60), "Attack Shark mouse (2.4 GHz receiver)"),
    ((0x1D57, 0xFA61), "Attack Shark mouse (wired)"),
    ((0x24AE, 0x1871), "Rapoo MT760 Mini"),
    ((0x1532, 0x057A), "Razer BlackShark V3"),
    ((0x373B, 0x10F0), "ATK 1K DONGLE-PAW"),
    ((0x373B, 0x107C), "ATK Mercury I / M1"),
    ((0x291D, 0x385D), "MCHOSE V9 PRO (headset)"),
    ((0x2DC8, 0x310A), "8BitDo Ultimate 2C"),
    ((0x2DC8, 0x301C), "8BitDo Ultimate 2C (idle dongle)"),
    ((0x054C, 0x0CE6), "DualSense (PS5)"),
    ((0x045E, 0x0B12), "Xbox Wireless Controller"),
    ((0x045E, 0x02E6), "Xbox Wireless Adapter"),
    ((0x045E, 0x028E), "Xbox 360 Controller"),
    ((0x045E, 0x02FF), "Xbox Controller"),
];

const DEAD_ENDS: &[((u16, u16), &str)] = &[
    ((0x291D, 0x385D), "No battery through the dongle (receiver firmware 0004); over Bluetooth, Windows reports it."),
    ((0x2DC8, 0x310A), "No path through the dongle: XInput falsely reports \"wired\". Over Bluetooth, Windows reports it."),
    ((0x04CA, 0x00BD), "No battery path through this receiver: the keyboard only answers a command nobody has documented."),
];

const KINDS: &[((u16, u16), Kind)] = &[
    ((0x1D57, 0xFA60), Kind::Mouse),
    ((0x1D57, 0xFA65), Kind::Mouse),
    ((0x1D57, 0xFA61), Kind::Mouse),
    ((0x1D57, 0xFA55), Kind::Mouse),
    ((0x093A, 0x522C), Kind::Mouse),
    ((0x093A, 0x622C), Kind::Mouse),
    ((0x24AE, 0x1871), Kind::Mouse),
    ((0x1532, 0x057A), Kind::Headset),
    ((0x0B05, 0x1B84), Kind::Headset),
    ((0x373B, 0x10F0), Kind::Mouse),
    ((0x373B, 0x107C), Kind::Headset),
    ((0x291D, 0x385D), Kind::Headset),
    ((0x2DC8, 0x310A), Kind::Gamepad),
    ((0x2DC8, 0x301C), Kind::Gamepad),
    ((0x054C, 0x0CE6), Kind::Gamepad),
    ((0x045E, 0x0B12), Kind::Gamepad),
    ((0x045E, 0x02E6), Kind::Gamepad),
    ((0x045E, 0x028E), Kind::Gamepad),
    ((0x045E, 0x02FF), Kind::Gamepad),
    ((0x0951, 0x16B7), Kind::Microphone),
    ((0x03F0, 0x07B4), Kind::Microphone),
    ((0x03F0, 0x09AF), Kind::Microphone),
    ((0x04CA, 0x00BD), Kind::Keyboard),
];

/// Devices that only give their battery over the cable.
const CABLE_ONLY: &[(u16, u16)] = &[(0x054C, 0x0CE6), (0x1D57, 0xFA61)];

/// Makers whose every device is cable only, and single devices that are: these have no
/// battery, so there is nothing to read and nothing to report.
const WIRED_MAKERS: &[u16] = &[0x31E3 /* Wooting */];
const WIRED_ONLY: &[(u16, u16)] = &[(0x0951, 0x16B7), (0x03F0, 0x07B4), (0x03F0, 0x09AF)];

/// A second device a microphone shows up as, for its lights and dial: the microphone itself
/// is already listed, so this one is left out.
pub fn microphone_extra(name: &str) -> bool {
    is_microphone(name) && name.trim().to_lowercase().ends_with(" controller")
}

pub fn wired_only(vid: u16, pid: u16) -> bool {
    WIRED_MAKERS.contains(&vid) || WIRED_ONLY.contains(&(vid, pid))
}

fn look<T: Copy>(table: &[((u16, u16), T)], vid: u16, pid: u16) -> Option<T> {
    table.iter().find(|(k, _)| *k == (vid, pid)).map(|(_, v)| *v)
}

pub fn name(vid: u16, pid: u16) -> Option<&'static str> {
    look(NAMES, vid, pid)
}

/// Why this device has no battery to show, when that is known for certain.
pub fn dead_end(vid: u16, pid: u16) -> Option<&'static str> {
    look(DEAD_ENDS, vid, pid)
}

pub fn kind(vid: u16, pid: u16) -> Kind {
    look(KINDS, vid, pid).unwrap_or_default()
}

pub fn origin(vid: u16, pid: u16) -> Origin {
    if CABLE_ONLY.contains(&(vid, pid)) { Origin::Cable } else { Origin::Dongle }
}

/// What a device is, from the kinds of HID collection it has.
pub fn kind_from_usages(usages: impl Iterator<Item = (u16, u16)>) -> Kind {
    let set: Vec<(u16, u16)> = usages.collect();
    if set.contains(&(1, 4)) || set.contains(&(1, 5)) {
        Kind::Gamepad
    } else if set.iter().any(|u| u.0 == 0x0B) {
        Kind::Headset
    } else if set.contains(&(1, 2)) {
        Kind::Mouse
    } else if set.contains(&(1, 6)) {
        Kind::Keyboard
    } else {
        Kind::Generic
    }
}

/// A microphone, told by its name: it reports the same few media keys a keyboard or headset
/// can, so its connections alone don't say what it is.
pub fn is_microphone(name: &str) -> bool {
    let n = name.to_lowercase();
    let models = ["microphone", "quadcast", "solocast", "duocast", "procast", "yeti", "snowball", "seiren", "elgato wave", "rode nt", "rode podmic", "at2020", "shure mv", "fifine", "maono"];
    models.iter().any(|m| n.contains(m)) || n.split(|c: char| !c.is_alphanumeric()).any(|w| w == "mic")
}

/// What a Bluetooth device is, from its class of device, or failing that its name.
pub fn bluetooth_kind(class_of_device: Option<u32>, name: &str) -> Kind {
    if let Some(cod) = class_of_device.filter(|c| *c != 0) {
        let (major, minor) = ((cod >> 8) & 0x1F, (cod >> 2) & 0x3F);
        if major == 0x04 {
            return Kind::Headset;
        }
        if major == 0x05 {
            if matches!(minor & 0x0F, 0x01 | 0x02) {
                return Kind::Gamepad;
            }
            if minor & 0x20 != 0 {
                return Kind::Mouse;
            }
            if minor & 0x10 != 0 {
                return Kind::Keyboard;
            }
        }
    }
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if is_microphone(name) {
        Kind::Microphone
    } else if has(&["mouse"]) {
        Kind::Mouse
    } else if has(&["keyboard"]) {
        Kind::Keyboard
    } else if has(&["controller", "gamepad", "8bitdo", "dualsense"]) {
        Kind::Gamepad
    } else if has(&["buds", "headset", "headphone", "earbud"]) {
        Kind::Headset
    } else {
        Kind::Generic
    }
}

/// A rough number for a rough level, for sorting and colouring only.
pub fn approx_percent(level: &str) -> u8 {
    match level {
        "EMPTY" => 5,
        "LOW" => 20,
        "MEDIUM" => 60,
        "FULL" => 95,
        _ => 50,
    }
}

pub fn level_label(level: &str) -> &str {
    match level {
        "EMPTY" => "Empty",
        "LOW" => "Low",
        "MEDIUM" => "Medium",
        "FULL" => "Full",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_told_apart_by_what_they_report() {
        assert_eq!(kind(0x054C, 0x0CE6), Kind::Gamepad);
        assert_eq!(kind(0x1234, 0x5678), Kind::Generic);
        assert_eq!((origin(0x054C, 0x0CE6), origin(0x1D57, 0xFA60)), (Origin::Cable, Origin::Dongle));
        assert_eq!(kind_from_usages([(1, 6), (1, 2)].into_iter()), Kind::Mouse);
        assert_eq!(kind_from_usages([(1, 6), (0x0C, 1)].into_iter()), Kind::Keyboard);
        assert_eq!(kind_from_usages([(0x0B, 5), (1, 6)].into_iter()), Kind::Headset);
        assert_eq!(kind_from_usages([(1, 5)].into_iter()), Kind::Gamepad);
        // Bluetooth: the class of device first, then the name.
        assert_eq!(bluetooth_kind(Some(0x0004_0418), "x"), Kind::Headset);
        assert_eq!(bluetooth_kind(Some(0x0000_0580), "x"), Kind::Mouse);
        assert_eq!(bluetooth_kind(Some(0x0000_0540), "x"), Kind::Keyboard);
        assert_eq!(bluetooth_kind(Some(0x0000_0508), "x"), Kind::Gamepad);
        assert_eq!(bluetooth_kind(None, "Galaxy Buds2"), Kind::Headset);
        // A microphone is not a keyboard, whatever media keys it has; and "Microsoft" is no mic.
        assert_eq!(kind(0x0951, 0x16B7), Kind::Microphone);
        assert!(wired_only(0x03F0, 0x07B4) && microphone_extra("HyperX QuadCast 2 Controller") && !microphone_extra("HyperX QuadCast 2") && !microphone_extra("Xbox Wireless Controller"));
        assert!(is_microphone("HyperX QuadCast S") && is_microphone("USB Mic") && is_microphone("Blue Yeti X"));
        assert!(!is_microphone("Microsoft Keyboard") && !is_microphone("Dynamic Keys 60") && !is_microphone("Wooting 60HE+"));
        assert_eq!(bluetooth_kind(Some(0), "MX Keys Keyboard"), Kind::Keyboard);
        assert_eq!((approx_percent("LOW"), level_label("MEDIUM")), (20, "Medium"));
        assert!(wired_only(0x0951, 0x16B7) && wired_only(0x31E3, 0x1322) && !wired_only(0x046D, 0xC547) && dead_end(0x04CA, 0x00BD).is_some() && name(0x24AE, 0x1871) == Some("Rapoo MT760 Mini"));
    }
}
