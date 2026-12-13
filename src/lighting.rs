//! Lights up PlayStation controllers while the virtual controller is on. Normally Steam or the game
//! sets the lightbar, but they can't see a hidden controller, so it would stay dark. Padloom is
//! allowed through HidHide, so it writes the light itself. USB only (Bluetooth needs a checksum).

use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

/// Padloom violet.
const COLOUR: [u8; 3] = [0x7C, 0x6C, 0xFF];

#[derive(Debug, PartialEq)]
enum Pad {
    DualSense,
    Ds4,
}

/// Which controller a HID path belongs to. The first-version DualShock 4 (05C4) is skipped: it has
/// the same ID as Padloom's own virtual PS4 controller.
fn pad_kind(path: &str) -> Option<Pad> {
    let p = path.to_ascii_lowercase();
    if !p.contains("vid_054c") {
        return None;
    }
    if p.contains("pid_0ce6") || p.contains("pid_0df2") {
        Some(Pad::DualSense)
    } else if p.contains("pid_09cc") {
        Some(Pad::Ds4)
    } else {
        None
    }
}

/// The USB output report that sets the lightbar and player light, or None if `len` isn't USB.
fn report(pad: &Pad, len: usize) -> Option<Vec<u8>> {
    let [r, g, b] = COLOUR;
    match pad {
        Pad::DualSense if len == 48 || len == 64 => {
            let mut v = vec![0u8; len];
            v[0] = 0x02;
            v[2] = 0x04 | 0x10; // lightbar + player lights
            v[39] = 0x02; // lightbar setup
            v[42] = 0x02; // end the start-up light so ours shows
            v[43] = 0x00; // full brightness
            v[44] = 0x04; // middle player light
            v[45] = r;
            v[46] = g;
            v[47] = b;
            Some(v)
        }
        Pad::Ds4 if len == 32 || len == 64 => {
            let mut v = vec![0u8; len];
            v[0] = 0x05;
            v[1] = 0x02; // lightbar
            v[6] = r;
            v[7] = g;
            v[8] = b;
            Some(v)
        }
        _ => None,
    }
}

pub fn hid_paths() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut guid = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(&guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return out;
        }
        let mut i = 0;
        loop {
            let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, i, &mut data) == 0 {
                break;
            }
            i += 1;
            let mut need = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &data, std::ptr::null_mut(), 0, &mut need, std::ptr::null_mut());
            if need == 0 {
                continue;
            }
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, detail, need, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                continue;
            }
            let p = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
            let n = (0..).take_while(|&k| *p.add(k) != 0).count();
            out.push(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

fn write_light(path: &str, pad: &Pad) -> bool {
    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
    unsafe {
        let h = CreateFileW(wide.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut ok = false;
        let mut pre = 0isize;
        if HidD_GetPreparsedData(h, &mut pre) != 0 {
            let mut caps: HIDP_CAPS = std::mem::zeroed();
            if HidP_GetCaps(pre, &mut caps) == HIDP_STATUS_SUCCESS {
                if let Some(r) = report(pad, caps.OutputReportByteLength as usize) {
                    let mut wrote = 0u32;
                    ok = WriteFile(h, r.as_ptr(), r.len() as u32, &mut wrote, std::ptr::null_mut()) != 0;
                }
            }
            HidD_FreePreparsedData(pre);
        }
        CloseHandle(h);
        ok
    }
}

/// Sets the light on every connected PlayStation controller. Returns how many were lit.
pub fn light_all() -> usize {
    hid_paths().iter().filter_map(|p| pad_kind(p).map(|k| (p, k))).filter(|(p, k)| write_light(p, k)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_real_pads_only() {
        assert_eq!(pad_kind(r"\\?\hid#vid_054c&pid_0ce6&mi_03#8&e7e10de&0&0000#{4d1e55b2}"), Some(Pad::DualSense));
        assert_eq!(pad_kind(r"\\?\hid#vid_054c&pid_05c4#2&18dd2c13#{4d1e55b2}"), None);
        assert_eq!(pad_kind(r"\\?\hid#vid_045e&pid_02ea#x"), None);
        let r = report(&Pad::DualSense, 48).unwrap();
        assert_eq!((r[0], r[45], r[46], r[47]), (0x02, 0x7C, 0x6C, 0xFF));
        assert!(report(&Pad::DualSense, 547).is_none(), "Bluetooth is left alone");
    }
}

#[cfg(test)]
mod hardware {
    /// Run by hand with a controller plugged in: cargo test --release lights_real_pad -- --ignored
    #[test]
    #[ignore]
    fn lights_real_pad() {
        for p in super::hid_paths().iter().filter(|p| p.to_ascii_lowercase().contains("vid_054c")) {
            println!("{p} -> {:?}", super::pad_kind(p));
        }
        println!("lit {}", super::light_all());
    }
}
