// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/BluetoothPnpProvider.cs, Interop/BluetoothBatteryNodes.cs and
// Interop/DeviceProperties.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! Any Bluetooth device whose battery Windows already knows. The device itself is never
//! touched: this reads a property Windows keeps for it, the same number shown in Settings >
//! Bluetooth. It was Windows that talked to the device over the radio; here only the result it
//! stored is read. Nothing is opened and nothing is sent.
//!
//! The two kinds of Bluetooth keep things in different places:
//!  - Low Energy (BTHLE): battery and connection are on the same node, the device's own
//!    (`BTHLE\DEV_<address>`).
//!  - Classic (BTHENUM): the battery is on a child node, the hands-free service, and that child
//!    always says it is not connected, even with the headset playing. Only the device's own
//!    node (`BTHENUM\DEV_<address>`) knows about the connection.
//!
//! So every node is collected in one pass and then matched up by address: the only way not to
//! call a headset that is on "disconnected".
//!
//! The level freezes when the device turns off: Windows keeps the last one for good. That is
//! why a reading always carries Windows' own time for it, and why a device that is off is
//! listed as not connected, never as a reading from now.

use crate::battery::hid::Collection;
use crate::battery::{Entry, Origin, Reading, Standalone, Status, known};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::{BOOL, GetLastError};
use windows_sys::core::GUID;

// ---- Device properties ----

/// DEVPROPKEY. Only Windows reads the fields.
#[repr(C)]
#[allow(dead_code)]
struct DevPropKey {
    fmtid: GUID,
    pid: u32,
}

const BLUETOOTH_BATTERY: u128 = 0x104EA319_6EE2_4701_BD47_8DDBF425BBE5;
const BLUETOOTH_DEVICE: u128 = 0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A;
const DEVICE: u128 = 0xA45C254E_DF1C_4EFD_8020_67D146A850E0;

/// DEVPKEY_Bluetooth_Battery: the level Windows already knows.
const KEY_BATTERY: DevPropKey = DevPropKey { fmtid: GUID::from_u128(BLUETOOTH_BATTERY), pid: 2 };
/// When Windows last updated that level.
const KEY_BATTERY_UPDATED: DevPropKey = DevPropKey { fmtid: GUID::from_u128(BLUETOOTH_BATTERY), pid: 7 };
const KEY_ADDRESS: DevPropKey = DevPropKey { fmtid: GUID::from_u128(BLUETOOTH_DEVICE), pid: 1 };
const KEY_CLASS_OF_DEVICE: DevPropKey = DevPropKey { fmtid: GUID::from_u128(BLUETOOTH_DEVICE), pid: 10 };
const KEY_IS_CONNECTED: DevPropKey = DevPropKey { fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29), pid: 15 };
const KEY_FRIENDLY_NAME: DevPropKey = DevPropKey { fmtid: GUID::from_u128(DEVICE), pid: 14 };
const KEY_DEVICE_DESC: DevPropKey = DevPropKey { fmtid: GUID::from_u128(DEVICE), pid: 2 };

// Property types (devpropdef.h).
const TYPE_SBYTE: u32 = 0x02;
const TYPE_BYTE: u32 = 0x03;
const TYPE_INT16: u32 = 0x04;
const TYPE_UINT16: u32 = 0x05;
const TYPE_INT32: u32 = 0x06;
const TYPE_UINT32: u32 = 0x07;
const TYPE_FILETIME: u32 = 0x10;
const TYPE_BOOLEAN: u32 = 0x11;
const TYPE_STRING: u32 = 0x12;

// Declared here so the crate needs no extra windows-sys feature for this one function.
#[link(name = "setupapi", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetupDiGetDevicePropertyW(set: HDEVINFO, data: *const SP_DEVINFO_DATA, key: *const DevPropKey, kind: *mut u32, buffer: *mut u8, size: u32, required: *mut u32, flags: u32) -> BOOL;
}

/// A property's type and bytes, as Windows stores them.
fn read_raw(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DevPropKey) -> Option<(u32, Vec<u8>)> {
    unsafe {
        let (mut kind, mut required) = (0u32, 0u32);
        // The first call only asks how big it is.
        SetupDiGetDevicePropertyW(set, info, key, &mut kind, std::ptr::null_mut(), 0, &mut required, 0);
        if required == 0 {
            return None;
        }
        let mut buffer = vec![0u8; required as usize];
        (SetupDiGetDevicePropertyW(set, info, key, &mut kind, buffer.as_mut_ptr(), required, std::ptr::null_mut(), 0) != 0).then_some((kind, buffer))
    }
}

fn text(kind: u32, data: &[u8]) -> Option<String> {
    if kind != TYPE_STRING {
        return None;
    }
    let wide: Vec<u16> = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let s = String::from_utf16_lossy(&wide);
    let s = s.trim_end_matches('\0').trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// A whole number of up to 32 bits, whatever type it comes as (the battery is a byte, the
/// class of device a 32-bit number). Another type, or too few bytes, is nothing.
fn number(kind: u32, data: &[u8]) -> Option<i32> {
    match kind {
        TYPE_BYTE | TYPE_SBYTE if !data.is_empty() => Some(data[0] as i32),
        TYPE_UINT16 | TYPE_INT16 if data.len() >= 2 => Some(u16::from_le_bytes([data[0], data[1]]) as i32),
        TYPE_UINT32 | TYPE_INT32 if data.len() >= 4 => Some(i32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        _ => None,
    }
}

fn boolean(kind: u32, data: &[u8]) -> Option<bool> {
    (kind == TYPE_BOOLEAN && !data.is_empty()).then(|| data[0] != 0)
}

/// A Windows file time: 100-nanosecond steps since 1601. Zero, negative, before 1970 or too
/// far ahead to hold is nothing.
fn file_time(kind: u32, data: &[u8]) -> Option<SystemTime> {
    /// From 1601 to 1970, in 100-nanosecond steps.
    const TO_1970: u64 = 116_444_736_000_000_000;
    if kind != TYPE_FILETIME || data.len() < 8 {
        return None;
    }
    let ticks = i64::from_le_bytes(data[..8].try_into().ok()?);
    let since_1970 = u64::try_from(ticks).ok().filter(|t| *t > 0)?.checked_sub(TO_1970)?;
    UNIX_EPOCH.checked_add(Duration::new(since_1970 / 10_000_000, (since_1970 % 10_000_000) as u32 * 100))
}

// ---- The Bluetooth nodes ----

/// One Bluetooth device node as found, before a child is matched with its device.
#[derive(Clone, Debug, Default, PartialEq)]
struct RawNode {
    enumerator: String,
    /// Lower-case hex with no separators.
    address: String,
    name: Option<String>,
    percent: Option<i32>,
    updated: Option<SystemTime>,
    connected: bool,
    /// The device's own node, not one of its services.
    root: bool,
    class_of_device: Option<u32>,
}

/// A Bluetooth device whose battery Windows already knows.
#[derive(Clone, Debug, PartialEq)]
struct Device {
    /// Lower-case hex with no separators: a stable key.
    address: String,
    name: String,
    percent: i32,
    /// When Windows updated the level, if the node says.
    updated: Option<SystemTime>,
    connected: bool,
    low_energy: bool,
    /// Classic Bluetooth's class of device. Low Energy has none.
    class_of_device: Option<u32>,
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn instance_id(set: HDEVINFO, info: &SP_DEVINFO_DATA) -> String {
    let mut buf = [0u16; 1024];
    if unsafe { SetupDiGetDeviceInstanceIdW(set, info, buf.as_mut_ptr(), buf.len() as u32, std::ptr::null_mut()) } == 0 {
        return String::new();
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

fn describe(set: HDEVINFO, info: &SP_DEVINFO_DATA) -> Option<RawNode> {
    let id = instance_id(set, info);
    let enumerator = id.split('\\').next().unwrap_or_default().to_string();
    // Only the Bluetooth tree matters: BTHENUM, BTHLE, BTHLEDEVICE, BTH...
    if !starts_with_ignore_case(&enumerator, "BTH") {
        return None;
    }
    let raw = |key: &DevPropKey| read_raw(set, info, key);
    let string = |key: &DevPropKey| raw(key).and_then(|(kind, data)| text(kind, &data));
    let whole = |key: &DevPropKey| raw(key).and_then(|(kind, data)| number(kind, &data));
    let address = string(&KEY_ADDRESS)?;
    Some(RawNode {
        // The device's own node is BTHLE\DEV_<address> or BTHENUM\DEV_<address>; the others
        // are its services. Only the device's own node knows whether it is connected.
        root: id.to_ascii_uppercase().contains("\\DEV_"),
        enumerator,
        address: normalize_address(&address),
        name: string(&KEY_FRIENDLY_NAME).or_else(|| string(&KEY_DEVICE_DESC)),
        percent: whole(&KEY_BATTERY),
        updated: raw(&KEY_BATTERY_UPDATED).and_then(|(kind, data)| file_time(kind, &data)),
        connected: raw(&KEY_IS_CONNECTED).and_then(|(kind, data)| boolean(kind, &data)).unwrap_or(false),
        class_of_device: whole(&KEY_CLASS_OF_DEVICE).map(|c| c as u32),
    })
}

/// Every Bluetooth node present. Only what Windows stores about them is read.
fn scan() -> Vec<RawNode> {
    let mut nodes = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_ALLCLASSES);
        if set == -1 {
            crate::battery::log(&format!("Bluetooth: SetupDiGetClassDevs failed (error {})", GetLastError()));
            return nodes;
        }
        for index in 0.. {
            let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(set, index, &mut info) == 0 {
                break;
            }
            nodes.extend(describe(set, &info));
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    nodes
}

/// Matches up the nodes of one device: the level comes from whichever node has it (for
/// classic Bluetooth, the service's child), the connection from any node that says so, and the
/// name from the device's own node, because the child's carries the name of the service.
fn merge(nodes: &[RawNode]) -> Vec<Device> {
    // Grouped by address, in the order the addresses first appear.
    let mut groups: Vec<(&str, Vec<&RawNode>)> = Vec::new();
    for n in nodes {
        match groups.iter_mut().find(|(address, _)| address.eq_ignore_ascii_case(&n.address)) {
            Some((_, group)) => group.push(n),
            None => groups.push((&n.address, vec![n])),
        }
    }
    let mut result = Vec::new();
    for (address, group) in &groups {
        // Among several with a level, the newest one counts. The sort keeps equals in order.
        let mut with_battery: Vec<&RawNode> = group.iter().copied().filter(|n| n.percent.is_some_and(|p| (0..=100).contains(&p))).collect();
        with_battery.sort_by(|a, b| b.updated.cmp(&a.updated));
        let Some(best) = with_battery.first().copied() else { continue };
        let Some(percent) = best.percent else { continue };
        let root = group.iter().copied().find(|n| n.root);
        let name = root
            .and_then(|r| clean_name(r.name.as_deref()))
            .or_else(|| clean_name(best.name.as_deref()))
            .or_else(|| group.iter().find_map(|n| clean_name(n.name.as_deref())))
            .unwrap_or_else(|| format!("Bluetooth {address}"));
        result.push(Device {
            address: address.to_lowercase(),
            name,
            percent,
            updated: best.updated,
            connected: group.iter().any(|n| n.connected),
            low_energy: group.iter().any(|n| starts_with_ignore_case(&n.enumerator, "BTHLE")),
            class_of_device: group.iter().find_map(|n| n.class_of_device.filter(|c| *c != 0)),
        });
    }
    result.sort_by_key(|d| d.name.to_lowercase());
    result
}

/// The service's node is called "Headset X Hands-Free AG". The device's name is what the
/// person knows; the service's name on the end only clutters the list.
fn clean_name(name: Option<&str>) -> Option<String> {
    let mut s = name?.trim();
    for suffix in [" Hands-Free AG", " Hands-Free", " Stereo", " AG"] {
        let cut = s.len().wrapping_sub(suffix.len());
        if s.get(cut..).is_some_and(|tail| tail.eq_ignore_ascii_case(suffix)) {
            s = s[..cut].trim_end();
        }
    }
    (!s.is_empty()).then(|| s.to_string())
}

/// Lower-case hex with no separators: Low Energy gives lower case, classic upper case.
fn normalize_address(address: &str) -> String {
    address.chars().filter(char::is_ascii_hexdigit).map(|c| c.to_ascii_lowercase()).collect()
}

/// a1b2c3d4e5f6 becomes A1:B2:C3:D4:E5:F6, for showing only.
fn format_address(address: &str) -> String {
    let upper = address.to_uppercase();
    if upper.len() != 12 || !upper.is_ascii() {
        return upper;
    }
    upper.as_bytes().chunks(2).map(|pair| String::from_utf8_lossy(pair).into_owned()).collect::<Vec<_>>().join(":")
}

fn to_reading(device: &Device) -> Reading {
    let reading = Reading::percentage(device.percent);
    if reading.status != Status::Ok {
        return reading;
    }
    let reading = match (device.connected, device.updated) {
        // Turned off: the number is the last one Windows saw, not the one now.
        (false, Some(_)) => reading.detail("disconnected; last known value"),
        (false, None) => reading.detail("disconnected; Windows didn't say when it read it"),
        (true, None) => reading.detail("Windows didn't say when it read it"),
        (true, Some(_)) => reading,
    };
    match device.updated {
        Some(when) => reading.seen(when),
        None => reading,
    }
}

fn to_entry(device: &Device) -> Entry {
    Entry {
        hardware_id: format_address(&device.address),
        provider: NAME,
        kind: known::bluetooth_kind(device.class_of_device, &device.name),
        origin: Origin::Bluetooth,
        connected: device.connected,
        // It only reads what Windows already stored, so it can be read again by itself
        // without touching the device.
        live: device.connected,
        ..Entry::new(&format!("bt:{}", device.address), &device.name, to_reading(device))
    }
}

const NAME: &str = "Bluetooth";

struct Bluetooth;

impl Standalone for Bluetooth {
    fn name(&self) -> &'static str {
        NAME
    }

    fn discover(&mut self, _all: &[Collection]) -> Vec<Entry> {
        merge(&scan()).iter().map(to_entry).collect()
    }

    fn is_bluetooth(&self) -> bool {
        true
    }
}

pub fn provider() -> Box<dyn Standalone> {
    Box::new(Bluetooth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Kind;

    fn stamp() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_788_798_883)
    }

    fn node(enumerator: &str, address: &str, name: &str, percent: Option<i32>, updated: Option<SystemTime>, connected: bool, root: bool) -> RawNode {
        RawNode { enumerator: enumerator.into(), address: normalize_address(address), name: Some(name.into()), percent, updated, connected, root, class_of_device: None }
    }

    fn device(connected: bool, updated: Option<SystemTime>) -> Device {
        Device { address: "a0b1c2d3e4f5".into(), name: "8BitDo".into(), percent: 99, updated, connected, low_energy: true, class_of_device: None }
    }

    #[test]
    fn a_classic_headset_takes_its_level_from_the_child_and_the_rest_from_the_device() {
        // The real case of a Moondrop headset: the battery is on the hands-free child, which
        // says it is disconnected even while the headset plays.
        let found = merge(&[
            node("BTHENUM", "0A1B2C3D4E5F", "Moondrop Space Travel", None, None, true, true),
            node("BTHENUM", "0A1B2C3D4E5F", "Moondrop Space Travel Hands-Free AG", Some(100), Some(stamp()), false, false),
        ]);
        assert_eq!(found.len(), 1);
        let d = &found[0];
        assert_eq!((d.address.as_str(), d.name.as_str(), d.percent), ("0a1b2c3d4e5f", "Moondrop Space Travel", 100));
        assert!(d.connected && !d.low_energy);
        assert_eq!(d.updated, Some(stamp()));
    }

    #[test]
    fn a_low_energy_device_has_everything_on_its_own_node() {
        let found = merge(&[node("BTHLE", "a0b1c2d3e4f5", "8BitDo Ultimate 2C Wireless", Some(99), Some(stamp()), true, true)]);
        assert_eq!(found.len(), 1);
        assert!(found[0].percent == 99 && found[0].low_energy && found[0].connected);
    }

    #[test]
    fn the_newest_level_wins_and_a_device_without_one_is_left_out() {
        let later = stamp() + Duration::from_secs(300);
        let found = merge(&[node("BTHENUM", "aabbccddeeff", "Headset", Some(40), Some(stamp()), false, false), node("BTHENUM", "aabbccddeeff", "Headset", Some(55), Some(later), false, false)]);
        assert_eq!((found.len(), found[0].percent, found[0].updated), (1, 55, Some(later)));
        assert!(merge(&[node("BTHENUM", "aabbccddeeff", "Keyboard", None, None, true, true)]).is_empty());
        assert!(merge(&[]).is_empty());
    }

    #[test]
    fn a_level_outside_0_to_100_is_never_shown() {
        for bad in [-1, 101, 255] {
            assert!(merge(&[node("BTHLE", "aabbccddeeff", "Mouse", Some(bad), Some(stamp()), true, true)]).is_empty(), "{bad}");
            let r = to_reading(&Device { percent: bad, ..device(true, Some(stamp())) });
            assert_eq!((r.status, r.percent), (Status::NoData, None), "{bad}");
        }
        // A good value on another node of the same device is still used.
        let found = merge(&[node("BTHENUM", "aabbccddeeff", "Mouse", Some(255), Some(stamp() + Duration::from_secs(60)), true, true), node("BTHENUM", "aabbccddeeff", "Mouse", Some(70), Some(stamp()), false, false)]);
        assert_eq!(found[0].percent, 70);
    }

    #[test]
    fn devices_are_listed_by_name_and_named_even_without_one() {
        let found = merge(&[
            RawNode { address: "bbbbbbbbbbbb".into(), percent: Some(10), ..node("BTHLE", "", "zeta", None, None, true, true) },
            RawNode { address: "aaaaaaaaaaaa".into(), name: None, percent: Some(20), class_of_device: Some(0x0000_0580), ..Default::default() },
            RawNode { address: "cccccccccccc".into(), percent: Some(30), ..node("BTHLE", "", "Alpha", None, None, true, true) },
        ]);
        assert_eq!(found.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Bluetooth aaaaaaaaaaaa", "zeta"]);
        assert_eq!(found[1].class_of_device, Some(0x0000_0580));
    }

    #[test]
    fn addresses_and_names_are_tidied() {
        // Addresses come in different cases depending on the kind of Bluetooth.
        assert_eq!(normalize_address("0A1B2C3D4E5F"), "0a1b2c3d4e5f");
        assert_eq!(normalize_address("0a:1b:2c:3d:4e:5f"), "0a1b2c3d4e5f");
        assert_eq!(format_address("a0b1c2d3e4f5"), "A0:B1:C2:D3:E4:F5");
        assert_eq!(format_address("abc"), "ABC");
        assert_eq!(clean_name(Some("MCHOSE V9 PRO Hands-Free AG")).as_deref(), Some("MCHOSE V9 PRO"));
        assert_eq!(clean_name(Some("  Buds stereo ")).as_deref(), Some("Buds"));
        assert_eq!(clean_name(Some("Fone é")).as_deref(), Some("Fone é"));
        assert_eq!(clean_name(Some("   ")), None);
        assert_eq!(clean_name(None), None);
    }

    #[test]
    fn a_reading_carries_the_time_windows_gave_it() {
        // The level freezes when the device turns off: the reading keeps Windows' time and
        // says why, never passing as a reading from now.
        let off = to_reading(&device(false, Some(stamp())));
        assert_eq!((off.status, off.percent, off.observed), (Status::Ok, Some(99), Some(stamp())));
        assert_eq!(off.detail.as_deref(), Some("disconnected; last known value"));
        let on = to_reading(&device(true, Some(stamp())));
        assert_eq!((on.detail.as_deref(), on.observed), (None, Some(stamp())));
        assert!(to_reading(&device(true, None)).detail.is_some() && to_reading(&device(false, None)).detail.is_some());
    }

    #[test]
    fn rows_are_keyed_by_address_and_marked_as_bluetooth() {
        let e = to_entry(&Device { name: "MX Keys Keyboard".into(), ..device(true, Some(stamp())) });
        assert_eq!((e.key.as_str(), e.hardware_id.as_str(), e.provider), ("bt:a0b1c2d3e4f5", "A0:B1:C2:D3:E4:F5", "Bluetooth"));
        assert_eq!((e.kind, e.origin, e.connected, e.live), (Kind::Keyboard, Origin::Bluetooth, true, true));
        // Turned off: kept, but neither connected nor live.
        let e = to_entry(&device(false, Some(stamp())));
        assert!(!e.connected && !e.live && e.reading.percent == Some(99));
        assert!(provider().is_bluetooth() && provider().name() == "Bluetooth");
    }

    #[test]
    fn stored_properties_are_read_by_their_type() {
        assert_eq!(number(TYPE_BYTE, &[85]), Some(85));
        assert_eq!(number(TYPE_INT16, &300i16.to_le_bytes()), Some(300));
        assert_eq!(number(TYPE_UINT32, &0x0024_0404u32.to_le_bytes()), Some(0x0024_0404));
        // Text is not a number, and neither is a value cut short.
        assert_eq!(number(TYPE_STRING, &[0x38, 0, 0x35, 0]), None);
        assert_eq!(number(TYPE_UINT32, &[1, 2]), None);
        assert_eq!(number(TYPE_BYTE, &[]), None);
        assert_eq!(boolean(TYPE_BOOLEAN, &[0xFF]), Some(true));
        assert_eq!(boolean(TYPE_BOOLEAN, &[0]), Some(false));
        assert_eq!(boolean(TYPE_BYTE, &[1]), None);
        let wide: Vec<u8> = " Buds \0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(text(TYPE_STRING, &wide).as_deref(), Some("Buds"));
        assert_eq!(text(TYPE_STRING, &[0, 0]), None);
        assert_eq!(text(TYPE_BYTE, &wide), None);
    }

    #[test]
    fn a_file_time_becomes_a_time_or_nothing() {
        let at_1970 = 116_444_736_000_000_000i64;
        assert_eq!(file_time(TYPE_FILETIME, &at_1970.to_le_bytes()), Some(UNIX_EPOCH));
        assert_eq!(file_time(TYPE_FILETIME, &(at_1970 + 15_000_000).to_le_bytes()), Some(UNIX_EPOCH + Duration::from_millis(1500)));
        assert_eq!(file_time(TYPE_FILETIME, &0i64.to_le_bytes()), None);
        assert_eq!(file_time(TYPE_FILETIME, &(-5i64).to_le_bytes()), None);
        assert_eq!(file_time(TYPE_FILETIME, &[1, 2, 3]), None);
        assert_eq!(file_time(TYPE_UINT32, &at_1970.to_le_bytes()), None);
    }
}
