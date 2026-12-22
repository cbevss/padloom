//! Lights up PlayStation controllers while the virtual controller is on. Normally Steam or the game
//! sets the lightbar, but they can't see a hidden controller, so it would stay dark. Padloom is
//! allowed through HidHide, so it writes the light itself. USB only (Bluetooth needs a checksum).

use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::core::GUID;

/// Padloom violet.
pub const COLOUR: [u8; 3] = [0x7C, 0x6C, 0xFF];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pad {
    DualSense,
    Ds4,
}

/// Which controller a HID path belongs to, with its product ID. The first-version DualShock 4 (05C4) is skipped: it has
/// the same ID as Padloom's own virtual PS4 controller.
pub fn pad_kind(path: &str) -> Option<(Pad, u16)> {
    let p = path.to_ascii_lowercase();
    if !p.contains("vid_054c") {
        return None;
    }
    [(Pad::DualSense, 0x0CE6), (Pad::DualSense, 0x0DF2), (Pad::Ds4, 0x09CC)].into_iter().find(|(_, id)| p.contains(&format!("pid_{id:04x}")))
}

/// The USB output report that sets the lightbar and player light, or None if `len` isn't USB.
fn report(pad: &Pad, len: usize, colour: [u8; 3]) -> Option<Vec<u8>> {
    let [r, g, b] = colour;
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
    let mut guid = GUID::from_u128(0);
    unsafe { HidD_GetHidGuid(&mut guid) };
    interface_paths(&guid)
}

/// Paths of every connected device with this interface.
pub fn interface_paths(guid: &GUID) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return out;
        }
        let mut i = 0;
        loop {
            let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), guid, i, &mut data) == 0 {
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

/// An open device, closed when dropped.
pub struct Handle(HANDLE);
// A device handle can be used from any thread.
unsafe impl Send for Handle {}

impl Handle {
    fn open(path: &str) -> Option<Handle> {
        Self::open_with(path, 0)
    }

    /// For `control` only.
    pub fn open_overlapped(path: &str) -> Option<Handle> {
        Self::open_with(path, FILE_FLAG_OVERLAPPED)
    }

    fn open_with(path: &str, flags: u32) -> Option<Handle> {
        let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
        let h = unsafe { CreateFileW(wide.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, flags, std::ptr::null_mut()) };
        (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
    }

    /// Sends a driver request that may take forever to be answered, and puts the answer in `buf`.
    /// Returns whether it worked, or Err once `keep_waiting` says to give up.
    pub fn control(&self, code: u32, buf: &mut [u8], keep_waiting: impl Fn() -> bool) -> Result<bool, ()> {
        unsafe {
            let event = Handle(CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()));
            if event.0.is_null() {
                return Ok(false);
            }
            let mut o: OVERLAPPED = std::mem::zeroed();
            o.hEvent = event.0;
            let (p, len) = (buf.as_mut_ptr().cast(), buf.len() as u32);
            if DeviceIoControl(self.0, code, p, len, p, len, std::ptr::null_mut(), &mut o) == 0 && GetLastError() != ERROR_IO_PENDING {
                return Ok(false);
            }
            let mut wanted = true;
            while WaitForSingleObject(event.0, 250) == WAIT_TIMEOUT {
                if !keep_waiting() {
                    wanted = false;
                    CancelIoEx(self.0, &o);
                    break;
                }
            }
            // The driver may write to `buf` until this returns.
            let mut got = 0u32;
            let ok = GetOverlappedResult(self.0, &o, &mut got, 1) != 0;
            if wanted { Ok(ok) } else { Err(()) }
        }
    }

    pub fn write(&self, data: &[u8]) -> bool {
        let mut wrote = 0u32;
        unsafe { WriteFile(self.0, data.as_ptr(), data.len() as u32, &mut wrote, std::ptr::null_mut()) != 0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Opens a HID device for writing, with the length of its output reports.
pub fn open_output(path: &str) -> Option<(Handle, usize)> {
    let h = Handle::open(path)?;
    unsafe {
        let mut pre = 0isize;
        if HidD_GetPreparsedData(h.0, &mut pre) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let ok = HidP_GetCaps(pre, &mut caps) == HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(pre);
        ok.then_some((h, caps.OutputReportByteLength as usize))
    }
}

fn write_light(path: &str, pad: &Pad, colour: [u8; 3]) -> bool {
    open_output(path).is_some_and(|(h, len)| report(pad, len, colour).is_some_and(|r| h.write(&r)))
}

/// Sets the light on every connected PlayStation controller to a colour. Returns how many were lit.
pub fn light_all(colour: [u8; 3]) -> usize {
    hid_paths().iter().filter_map(|p| pad_kind(p).map(|(k, _)| (p, k))).filter(|(p, k)| write_light(p, k, colour)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_real_pads_only() {
        assert_eq!(pad_kind(r"\\?\hid#vid_054c&pid_0ce6&mi_03#8&e7e10de&0&0000#{4d1e55b2}"), Some((Pad::DualSense, 0x0CE6)));
        assert_eq!(pad_kind(r"\\?\hid#vid_054c&pid_05c4#2&18dd2c13#{4d1e55b2}"), None);
        assert_eq!(pad_kind(r"\\?\hid#vid_045e&pid_02ea#x"), None);
        let r = report(&Pad::DualSense, 48, COLOUR).unwrap();
        assert_eq!((r[0], r[45], r[46], r[47]), (0x02, 0x7C, 0x6C, 0xFF));
        assert!(report(&Pad::DualSense, 547, COLOUR).is_none(), "Bluetooth is left alone");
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
        println!("lit {}", super::light_all(super::COLOUR));
    }
}
