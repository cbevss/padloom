// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/XInputProvider.cs and Interop/XInputNative.cs.
// Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! Controller batteries as XInput reports them. Read-only: no vibration, nothing is written.
//!
//! Two things Joule learned on real hardware:
//!  - A battery type of WIRED is thrown away. The 8BitDo Ultimate 2C dongle pretends to be a
//!    wired Xbox 360 controller and always says WIRED and FULL: that is not a battery. Better
//!    to show nothing than something wrong.
//!  - The IG_nn at the end of a device's instance ID is not the XInput slot. The only way to
//!    know which device sits in a slot is XInputGetCapabilitiesEx, which has no name and is
//!    found by its number, 108.
//!
//! On a cable, as measured for Joule:
//!  - An 8BitDo is the same 2DC8:310A with WIRED on its cable and through its dongle. The only
//!    proof of the cable is the dongle showing up idle as 2DC8:301C: idle, it isn't talking to
//!    any controller.
//!  - An Xbox controller on its cable becomes 045E:02FF (through the adapter it is 045E:0B12).
//!    Just after plugging in it says DISCONNECTED and seconds later WIRED; both mean the cable.
//!    The proof is the product ID 02FF, not the vendor: generic dongles pass themselves off as
//!    a wired Xbox 360 controller (045E:028E) and say WIRED too.

use crate::battery::hid::Collection;
use crate::battery::{Entry, Kind, Origin, Reading, Standalone, Status, known};
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const NAME: &str = "XInput";

const VID_8BITDO: u16 = 0x2DC8;
const PID_8BITDO: u16 = 0x310A;
const PID_8BITDO_IDLE_DONGLE: u16 = 0x301C;
const VID_MICROSOFT: u16 = 0x045E;
const PID_XBOX_CABLE: u16 = 0x02FF;
/// XInput gives the controller's ID, not the adapter's (02E6).
const PID_XBOX_ADAPTER: u16 = 0x0B12;

const ERROR_SUCCESS: u32 = 0;
const BATTERY_DEVTYPE_GAMEPAD: u8 = 0;

const BATTERY_TYPE_DISCONNECTED: u8 = 0;
const BATTERY_TYPE_WIRED: u8 = 1;
const BATTERY_TYPE_ALKALINE: u8 = 2;
const BATTERY_TYPE_NIMH: u8 = 3;
const BATTERY_TYPE_UNKNOWN: u8 = 0xFF;

// ---- The XInput library ----

/// XINPUT_BATTERY_INFORMATION.
#[repr(C)]
#[derive(Default)]
struct BatteryInfo {
    kind: u8,
    level: u8,
}

/// What the unnamed XInputGetCapabilitiesEx fills in: XINPUT_CAPABILITIES, then the IDs. Only
/// the sub type and the IDs are read; the rest is there so they land in the right place.
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct CapabilitiesEx {
    kind: u8,
    sub_type: u8,
    flags: u16,
    /// XINPUT_GAMEPAD: 12 bytes.
    gamepad: [u16; 6],
    /// XINPUT_VIBRATION.
    vibration: [u16; 2],
    vid: u16,
    pid: u16,
    revision: u16,
    version: u32,
}

/// What GetProcAddress hands back.
type RawProc = unsafe extern "system" fn() -> isize;
/// The second argument is an XINPUT_STATE (16 bytes). Only the result is looked at.
type GetState = unsafe extern "system" fn(u32, *mut c_void) -> u32;
type GetBattery = unsafe extern "system" fn(u32, u8, *mut BatteryInfo) -> u32;
type GetCapabilitiesEx = unsafe extern "system" fn(u32, u32, u32, *mut CapabilitiesEx) -> u32;

struct Api {
    get_state: GetState,
    get_battery: GetBattery,
    /// Only xinput1_4.dll has it.
    get_capabilities_ex: Option<GetCapabilitiesEx>,
}

fn library(name: &str) -> HMODULE {
    unsafe { LoadLibraryW(crate::platform::wide(name).as_ptr()) }
}

fn state_and_battery(module: HMODULE) -> Option<(GetState, GetBattery)> {
    if module.is_null() {
        return None;
    }
    // The names are the documented exports, so the signatures are the documented ones.
    unsafe {
        let state = GetProcAddress(module, c"XInputGetState".as_ptr().cast())?;
        let battery = GetProcAddress(module, c"XInputGetBatteryInformation".as_ptr().cast())?;
        Some((std::mem::transmute::<RawProc, GetState>(state), std::mem::transmute::<RawProc, GetBattery>(battery)))
    }
}

/// xinput1_4.dll (Windows 8 and later), or failing that xinput1_3.dll. Loaded once and kept.
fn load() -> Option<Api> {
    let v14 = library("xinput1_4.dll");
    // Export number 108 of xinput1_4.dll, passed where a name would go.
    let get_capabilities_ex = if v14.is_null() { None } else { unsafe { GetProcAddress(v14, 108usize as *const u8).map(|f| std::mem::transmute::<RawProc, GetCapabilitiesEx>(f)) } };
    let (get_state, get_battery) = state_and_battery(v14).or_else(|| state_and_battery(library("xinput1_3.dll")))?;
    Some(Api { get_state, get_battery, get_capabilities_ex })
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(load).as_ref()
}

/// The real vendor ID, product ID and sub type of the controller in a slot.
fn capabilities(api: &Api, slot: u32) -> Option<(u16, u16, u8)> {
    let get = api.get_capabilities_ex?;
    let mut caps = CapabilitiesEx::default();
    (unsafe { get(1, slot, 0, &mut caps) } == ERROR_SUCCESS).then_some((caps.vid, caps.pid, caps.sub_type))
}

fn read_slot(api: &Api, slot: u32, vid: u16, pid: u16, idle_dongle: bool) -> Reading {
    let mut info = BatteryInfo::default();
    let result = unsafe { (api.get_battery)(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
    if result != ERROR_SUCCESS {
        return Reading::no_data(&format!("XInputGetBatteryInformation returned {result}"));
    }
    map_battery(info.kind, info.level, vid, pid, idle_dongle)
}

// ---- Pure parts ----

fn battery_type_name(kind: u8) -> String {
    match kind {
        BATTERY_TYPE_DISCONNECTED => "DISCONNECTED".to_string(),
        BATTERY_TYPE_WIRED => "WIRED".to_string(),
        BATTERY_TYPE_ALKALINE => "ALKALINE".to_string(),
        BATTERY_TYPE_NIMH => "NIMH".to_string(),
        BATTERY_TYPE_UNKNOWN => "UNKNOWN".to_string(),
        other => format!("0x{other:02X}"),
    }
}

fn sub_type_name(sub_type: u8) -> &'static str {
    match sub_type {
        1 => "Gamepad",
        2 => "Wheel",
        3 => "Arcade stick",
        4 => "Flight stick",
        5 => "Dance pad",
        6 => "Guitar",
        8 => "Drum kit",
        0x13 => "Arcade pad",
        _ => "Controller",
    }
}

/// What XInput's battery type and level mean. Kept apart from the calls into the library
/// because this is where the rule of throwing WIRED away lives.
/// `idle_dongle`: the 8BitDo dongle is plugged in and idle (2DC8:301C is present).
fn map_battery(battery_type: u8, battery_level: u8, vid: u16, pid: u16, idle_dongle: bool) -> Reading {
    let xbox_cable = vid == VID_MICROSOFT && pid == PID_XBOX_CABLE;
    // AA cells don't charge, so this doesn't promise "charging".
    let on_cable = || Reading::charging().detail("XInput doesn't report the level when wired");
    match battery_type {
        BATTERY_TYPE_WIRED => {
            if vid == VID_8BITDO && pid == PID_8BITDO && idle_dongle {
                return Reading::charging().detail("charging; the dongle is idle, so this is the cable");
            }
            if xbox_cable {
                return on_cable();
            }
            // With no proof of a cable, WIRED is the dongle's false value: dropped on purpose.
            Reading::no_data("the dongle presents itself as a wired controller; XInput doesn't report the real battery")
        }
        BATTERY_TYPE_DISCONNECTED => {
            if xbox_cable {
                return on_cable();
            }
            Reading::no_data("XInput reports a disconnected battery")
        }
        BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH => {
            let level = match battery_level {
                0 => "EMPTY",
                1 => "LOW",
                2 => "MEDIUM",
                3 => "FULL",
                _ => return Reading::no_data(&format!("unknown level 0x{battery_level:02X}")),
            };
            let kind = if battery_type == BATTERY_TYPE_ALKALINE { "alkaline" } else { "NiMH" };
            Reading::coarse(level).detail(&format!("{kind}, XInput only gives 4 bands"))
        }
        other => match known::dead_end(vid, pid) {
            Some(why) => Reading::no_data(why),
            None => Reading::no_data(&format!("battery type {}", battery_type_name(other))),
        },
    }
}

/// A key for the row: by the device's IDs when XInput gives them, else by slot. Two of the
/// same controller get the slot added so they stay apart.
fn slot_key(hardware_id: &str, slot: u32, used: &mut HashSet<String>) -> String {
    let mut key = if hardware_id.is_empty() { format!("xinput:slot{slot}") } else { format!("xinput:{hardware_id}") };
    if !used.insert(key.to_lowercase()) {
        key = format!("{key}#slot{slot}");
        used.insert(key.to_lowercase());
    }
    key
}

fn origin(reading: &Reading, vid: u16, pid: u16) -> Origin {
    if reading.status == Status::Charging {
        Origin::Cable
    } else if vid == VID_MICROSOFT && pid == PID_XBOX_ADAPTER {
        Origin::Adapter
    } else {
        Origin::Dongle
    }
}

struct XInput;

impl Standalone for XInput {
    fn name(&self) -> &'static str {
        NAME
    }

    fn discover(&mut self, all: &[Collection]) -> Vec<Entry> {
        // An idle dongle proves the cable of "an" 8BitDo; with two dongles (one in use, one
        // idle) the one in use would be read as the cable.
        let idle_dongle = all.iter().any(|c| c.vid == VID_8BITDO && c.pid == PID_8BITDO_IDLE_DONGLE);
        let mut found = Vec::new();
        let Some(api) = api() else {
            crate::battery::log("XInput isn't available on this PC");
            return found;
        };
        let mut used: HashSet<String> = HashSet::new();
        for slot in 0..4u32 {
            let mut state = [0u32; 4];
            if unsafe { (api.get_state)(slot, state.as_mut_ptr().cast()) } != ERROR_SUCCESS {
                // An empty slot.
                continue;
            }
            let (vid, pid, sub_type) = capabilities(api, slot).unwrap_or((0, 0, 1));
            // The Cyclone 2 already has its row from the GameSir provider; here it would only
            // be WIRED with no battery, a second row.
            if vid == super::gamesir::VID && pid == super::gamesir::PID {
                continue;
            }
            // The controller Padloom itself makes has no battery.
            if crate::battery::is_own(vid, pid) {
                continue;
            }
            let hardware_id = if vid != 0 || pid != 0 { known::id(vid, pid) } else { String::new() };
            let key = slot_key(&hardware_id, slot, &mut used);
            let name = known::name(vid, pid).map(str::to_string).unwrap_or_else(|| format!("{} (slot {})", sub_type_name(sub_type), slot + 1));
            let reading = read_slot(api, slot, vid, pid, idle_dongle);
            let origin = origin(&reading, vid, pid);
            found.push(Entry { hardware_id, provider: NAME, kind: Kind::Gamepad, origin, ..Entry::new(&key, &name, reading) });
        }
        found
    }
}

pub fn provider() -> Box<dyn Standalone> {
    Box::new(XInput)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(r: &Reading) -> (Status, Option<u8>, Option<&str>) {
        (r.status, r.percent, r.level.as_deref())
    }

    #[test]
    fn a_wired_battery_is_thrown_away_without_proof_of_a_cable() {
        // The 8BitDo dongle says WIRED and FULL all the time: never a reading.
        assert_eq!(shown(&map_battery(BATTERY_TYPE_WIRED, 3, 0x2DC8, 0x310A, false)), (Status::NoData, None, None));
        // The idle dongle (2DC8:301C present) proves the cable: then WIRED is true.
        assert_eq!(shown(&map_battery(BATTERY_TYPE_WIRED, 3, 0x2DC8, 0x310A, true)), (Status::Charging, None, None));
        // That proof is only for the 8BitDo.
        assert_eq!(map_battery(BATTERY_TYPE_WIRED, 3, 0x1234, 0x5678, true).status, Status::NoData);
        // A generic dongle passes itself off as a wired Xbox 360 pad: Microsoft's ID isn't enough.
        assert_eq!(map_battery(BATTERY_TYPE_WIRED, 3, 0x045E, 0x028E, false).status, Status::NoData);
    }

    #[test]
    fn an_xbox_controller_on_its_cable_is_shown_as_on_the_cable() {
        // 045E:02FF says DISCONNECTED just after plugging in and WIRED later.
        assert_eq!(shown(&map_battery(BATTERY_TYPE_DISCONNECTED, 0, 0x045E, 0x02FF, false)), (Status::Charging, None, None));
        assert_eq!(shown(&map_battery(BATTERY_TYPE_WIRED, 3, 0x045E, 0x02FF, false)), (Status::Charging, None, None));
    }

    #[test]
    fn real_batteries_give_one_of_four_levels() {
        let full = map_battery(BATTERY_TYPE_ALKALINE, 3, 0x045E, 0x0B12, false);
        assert_eq!(shown(&full), (Status::Ok, None, Some("FULL")));
        assert_eq!(full.detail.as_deref(), Some("alkaline, XInput only gives 4 bands"));
        let low = map_battery(BATTERY_TYPE_NIMH, 1, 0x045E, 0x0B12, false);
        assert_eq!(shown(&low), (Status::Ok, None, Some("LOW")));
        assert_eq!(low.detail.as_deref(), Some("NiMH, XInput only gives 4 bands"));
        assert_eq!(map_battery(BATTERY_TYPE_NIMH, 0, 0, 0, false).level.as_deref(), Some("EMPTY"));
        assert_eq!(map_battery(BATTERY_TYPE_ALKALINE, 2, 0, 0, false).level.as_deref(), Some("MEDIUM"));
    }

    #[test]
    fn anything_else_is_no_data() {
        assert_eq!(shown(&map_battery(BATTERY_TYPE_DISCONNECTED, 0, 0, 0, false)), (Status::NoData, None, None));
        assert_eq!(shown(&map_battery(BATTERY_TYPE_ALKALINE, 9, 0, 0, false)), (Status::NoData, None, None));
        assert_eq!(shown(&map_battery(BATTERY_TYPE_NIMH, 255, 0, 0, false)), (Status::NoData, None, None));
        // An unknown type: the reason is the known one for the device, or the type's name.
        let unknown = map_battery(BATTERY_TYPE_UNKNOWN, 0, 0x2DC8, 0x310A, false);
        assert_eq!(shown(&unknown), (Status::NoData, None, None));
        assert_eq!(unknown.detail.as_deref(), known::dead_end(0x2DC8, 0x310A));
        assert_eq!(map_battery(BATTERY_TYPE_UNKNOWN, 3, 0x1234, 0x5678, false).detail.as_deref(), Some("battery type UNKNOWN"));
        assert_eq!(map_battery(0x7B, 3, 0x1234, 0x5678, false).detail.as_deref(), Some("battery type 0x7B"));
    }

    #[test]
    fn each_slot_gets_its_own_key() {
        let mut used = HashSet::new();
        assert_eq!(slot_key("045E:0B12", 0, &mut used), "xinput:045E:0B12");
        // A second controller of the same kind stays a separate row.
        assert_eq!(slot_key("045E:0B12", 1, &mut used), "xinput:045E:0B12#slot1");
        // With no IDs from XInput, the slot is all there is.
        assert_eq!(slot_key("", 2, &mut used), "xinput:slot2");
        assert_eq!(slot_key("2DC8:310A", 3, &mut used), "xinput:2DC8:310A");
    }

    #[test]
    fn the_origin_follows_the_cable_and_the_adapter() {
        assert_eq!(origin(&Reading::charging(), 0x045E, 0x02FF), Origin::Cable);
        assert_eq!(origin(&Reading::coarse("FULL"), 0x045E, 0x0B12), Origin::Adapter);
        assert_eq!(origin(&Reading::no_data(""), 0x2DC8, 0x310A), Origin::Dongle);
        assert_eq!((sub_type_name(1), sub_type_name(2), sub_type_name(0x77)), ("Gamepad", "Wheel", "Controller"));
    }

    #[test]
    fn the_capabilities_are_laid_out_as_xinput_fills_them() {
        assert_eq!(std::mem::size_of::<CapabilitiesEx>(), 32);
        assert_eq!(std::mem::offset_of!(CapabilitiesEx, sub_type), 1);
        assert_eq!(std::mem::offset_of!(CapabilitiesEx, vid), 20);
        assert_eq!(std::mem::offset_of!(CapabilitiesEx, pid), 22);
        assert_eq!(std::mem::offset_of!(CapabilitiesEx, version), 28);
        assert_eq!(std::mem::size_of::<BatteryInfo>(), 2);
    }

    #[test]
    fn the_provider_is_named_xinput() {
        let p = provider();
        assert_eq!(p.name(), "XInput");
        assert!(!p.is_bluetooth() && !p.handles(0x045E, 0x0B12));
    }
}
