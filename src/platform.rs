//! Win32 helpers: foreground process, startup registration, single instance, window show/hide, key capture.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Lower-cased executable file name of the foreground window's process.
pub fn foreground_exe() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 || len == 0 || len as usize > buf.len() {
            return None;
        }
        let path = OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned();
        path.rsplit(['\\', '/']).next().map(|s| s.to_lowercase())
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Padloom";

pub fn set_launch_at_startup(enable: bool) -> Result<(), String> {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(RUN_KEY);
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key);
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed ({rc})"));
        }
        let name = wide(RUN_VALUE);
        let rc = if enable {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = wide(&format!("\"{}\" --minimized", exe.display()));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, cmd.as_ptr() as *const u8, (cmd.len() * 2) as u32)
        } else {
            let rc = RegDeleteValueW(key, name.as_ptr());
            if rc == ERROR_FILE_NOT_FOUND { ERROR_SUCCESS } else { rc }
        };
        RegCloseKey(key);
        if rc == ERROR_SUCCESS { Ok(()) } else { Err(format!("registry write failed ({rc})")) }
    }
}

/// Holds the named mutex for the process lifetime.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// Returns None when another instance already owns the mutex.
    pub fn acquire() -> Option<Self> {
        unsafe {
            let name = wide("Local\\PadloomSingleInstance");
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h.is_null() {
                return Some(Self(h));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub fn find_main_window() -> isize {
    unsafe { FindWindowW(std::ptr::null(), wide(crate::APP_NAME).as_ptr()) as isize }
}

pub fn show_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        ShowWindow(h, SW_SHOW);
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
}

pub fn hide_window(hwnd: isize) {
    if hwnd != 0 {
        unsafe { ShowWindow(hwnd as HWND, SW_HIDE) };
    }
}

/// Snapshot of which virtual keys are physically down, for the "press a key" capture.
pub fn keys_down() -> Vec<u16> {
    let mut v = Vec::new();
    for vk in 1u16..=0xFE {
        // Generic Shift/Ctrl/Alt are reported alongside their left/right variants; keep the specific ones.
        if matches!(vk, 0x10 | 0x11 | 0x12) {
            continue;
        }
        if unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0 {
            v.push(vk);
        }
    }
    v
}

/// Waits (bounded) for a process to exit; used after a self-update so the new exe can take the lock.
pub fn wait_for_pid(pid: u32, timeout_ms: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, timeout_ms);
            CloseHandle(h);
        }
    }
}

const AMGP_FILTER: &str = "AntiMicroX profile (*.amgp)\0*.amgp\0All files (*.*)\0*.*\0\0";

fn file_dialog(save: bool, owner: isize, default_name: &str) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = AMGP_FILTER.encode_utf16().collect();
    let mut buf = [0u16; 1024];
    for (i, c) in default_name.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = c;
    }
    let ext = wide("amgp");
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as HWND;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrDefExt = ext.as_ptr();
    ofn.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) } };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(std::path::PathBuf::from(OsString::from_wide(&buf[..len])))
}

pub fn open_amgp_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "")
}

pub fn save_amgp_dialog(owner: isize, default_name: &str) -> Option<std::path::PathBuf> {
    file_dialog(true, owner, default_name)
}

pub fn open_url(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
}

pub fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}
