// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Providers/RapooProvider.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! The Rapoo MT760 Mini mouse. Listening only.
//!
//! The report is 7 bytes: `BB B0 01 40 06 01 <battery>`, the battery a direct percentage.
//!
//! This mouse says nothing by itself: it only answers when the maker's software
//! (RapooOfficeDev.exe) asks, every 90 to 105 seconds. So the collection stays open and the
//! last value seen is kept with the time it arrived. Nothing is sent to the mouse. Without
//! that software running there is no new value, and the old one is shown with its age.

use crate::battery::hid::{self, Collection};
use crate::battery::{Ctx, Provider, Reading};

const VID: u16 = 0x24AE;
const PID: u16 = 0x1871;
const VENDOR_USAGE_PAGE: u16 = 0xFF00;
const VENDOR_USAGE: u16 = 0x0002;
const REPORT_LEN: usize = 7;
const MAKER_APP: &str = "rapooofficedev.exe";

fn is_battery_collection(c: &Collection) -> bool {
    c.vid == VID && c.pid == PID && c.usage_page == VENDOR_USAGE_PAGE && c.usage == VENDOR_USAGE && c.input_len == REPORT_LEN
}

/// The signature `BB B0 .. 40 .. .. battery`, with the battery at most 100.
pub(crate) fn parse_percent(r: &[u8]) -> Option<u8> {
    if r.len() < REPORT_LEN || r[0] != 0xBB || r[1] != 0xB0 || r[3] != 0x40 {
        return None;
    }
    (r[6] <= 100).then_some(r[6])
}

/// Without RapooOfficeDev.exe the mouse stays silent and the value only gets older.
fn maker_app_running() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            // When in doubt, the software isn't blamed.
            return true;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more && !found {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            found = String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(MAKER_APP);
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        found
    }
}

struct Rapoo {
    listener: hid::Listener,
}

pub fn provider() -> Box<dyn Provider> {
    Box::new(Rapoo { listener: hid::Listener::new("Rapoo", is_battery_collection, parse_percent, 1) })
}

impl Provider for Rapoo {
    fn name(&self) -> &'static str {
        "Rapoo"
    }

    fn ids(&self) -> Vec<(u16, u16)> {
        vec![(VID, PID)]
    }

    fn logical_key(&self, _vid: u16, _pid: u16) -> String {
        "rapoo:mt760".to_string()
    }

    fn display_name(&self, _ctx: &Ctx) -> String {
        "Rapoo MT760 Mini".to_string()
    }

    fn read(&mut self, ctx: &Ctx) -> Reading {
        if !ctx.is_present(VID, PID) {
            return Reading::disconnected().detail("MT760 dongle not present");
        }
        self.listener.ensure(ctx.all);
        if let Some((percent, seen)) = self.listener.last() {
            let reading = Reading::percentage(percent as i32).seen(seen);
            return if maker_app_running() { reading } else { reading.detail("Rapoo software closed") };
        }
        Reading::no_data(if self.listener.is_listening() { "the value arrives when the Rapoo software queries the mouse (every ~90 s)" } else { "couldn't open collection 0xFF00 to listen" })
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
    fn the_last_byte_is_the_percentage() {
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x40, 0x06, 0x01, 0x4B]), Some(75));
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x40, 0x06, 0x01, 0x64]), Some(100));
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x40, 0x06, 0x01, 0x01]), Some(1));
    }

    #[test]
    fn a_report_with_the_wrong_signature_or_level_is_ignored() {
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x40, 0x06, 0x01, 0x65]), None);
        assert_eq!(parse_percent(&[0xBA, 0xB0, 0x01, 0x40, 0x06, 0x01, 0x32]), None);
        assert_eq!(parse_percent(&[0xBB, 0xB1, 0x01, 0x40, 0x06, 0x01, 0x32]), None);
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x41, 0x06, 0x01, 0x32]), None);
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x40, 0x06, 0x01]), None);
        assert_eq!(parse_percent(&[0xBB, 0xB0, 0x01, 0x40, 0x06, 0x01, 0xFF]), None);
        assert_eq!(parse_percent(&[]), None);
    }

    #[test]
    fn only_the_vendor_collection_of_seven_bytes_is_listened_to() {
        let c = Collection { vid: VID, pid: PID, usage_page: 0xFF00, usage: 2, input_len: 7, ..Default::default() };
        assert!(is_battery_collection(&c));
        assert!(!is_battery_collection(&Collection { usage: 1, ..c.clone() }));
        assert!(!is_battery_collection(&Collection { input_len: 8, ..c.clone() }));
        assert!(!is_battery_collection(&Collection { pid: 0x1205, ..c }));
    }

    #[test]
    fn without_the_dongle_the_mouse_is_disconnected() {
        let mut p = provider();
        let ctx = Ctx { all: &[], claimed: Vec::new() };
        let r = p.read(&ctx);
        assert_eq!((r.status, r.percent), (Status::Disconnected, None));
        assert_eq!(p.logical_key(VID, PID), "rapoo:mt760");
    }
}
