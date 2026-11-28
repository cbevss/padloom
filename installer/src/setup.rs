//! Install logic: find old copies, close them, install per user, shortcuts, Apps & Features entry.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink};
use windows::core::{Interface, PCWSTR};

pub const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.exe"));
pub const VERSION: &str = env!("PAYLOAD_VERSION");
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Padloom";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const QUIT_EVENT: &str = "Local\\PadloomQuit";

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Test harness: PADLOOM_SETUP_SANDBOX=<dir> redirects every path, registry entry and process search into <dir>.
pub fn sandbox() -> Option<PathBuf> {
    std::env::var_os("PADLOOM_SETUP_SANDBOX").map(PathBuf::from)
}

fn reg_name(base: &str) -> String {
    if sandbox().is_some() { format!("{base}Sandbox") } else { base.to_string() }
}

pub fn install_dir() -> PathBuf {
    if let Some(s) = sandbox() {
        return s.join("Programs").join("Padloom");
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
    base.join("Programs").join("Padloom")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("Padloom.exe")
}

fn start_menu_link() -> Option<PathBuf> {
    if let Some(s) = sandbox() {
        return Some(s.join("StartMenu").join("Padloom.lnk"));
    }
    known_folder(&FOLDERID_Programs).map(|p| p.join("Padloom.lnk"))
}

fn desktop_link() -> Option<PathBuf> {
    if let Some(s) = sandbox() {
        return Some(s.join("Desktop").join("Padloom.lnk"));
    }
    known_folder(&FOLDERID_Desktop).map(|p| p.join("Padloom.lnk"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// "Padloom.exe", "Padloom (1).exe", "padloom-1.2.0.exe"; never the installer itself.
fn is_padloom_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("padloom") && n.ends_with(".exe") && !n.contains("setup") && !n.contains("install")
}

struct VersionInfo {
    product: String,
    version: String,
}

fn version_info(path: &Path) -> Option<VersionInfo> {
    unsafe {
        let wp = wide_path(path);
        let size = GetFileVersionInfoSizeW(PCWSTR(wp.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wp.as_ptr()), None, size, buf.as_mut_ptr() as *mut _).ok()?;
        let query = |q: &str| -> Option<(*mut core::ffi::c_void, u32)> {
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            let wq = wide(q);
            VerQueryValueW(buf.as_ptr() as *const _, PCWSTR(wq.as_ptr()), &mut ptr, &mut len).as_bool().then_some((ptr, len))
        };
        let (tp, tl) = query("\\VarFileInfo\\Translation")?;
        if tl < 4 {
            return None;
        }
        let lang = *(tp as *const u16);
        let cp = *(tp as *const u16).add(1);
        let string = |key: &str| -> Option<String> {
            let (p, l) = query(&format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\{key}"))?;
            let s = std::slice::from_raw_parts(p as *const u16, l as usize);
            let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
            Some(String::from_utf16_lossy(&s[..end]))
        };
        Some(VersionInfo { product: string("ProductName").unwrap_or_default(), version: string("FileVersion").unwrap_or_default() })
    }
}

/// Only real Padloom app builds count, judged by the version resource the build embeds.
fn padloom_version(path: &Path) -> Option<String> {
    let v = version_info(path)?;
    (v.product == "Padloom").then_some(v.version)
}

struct Proc {
    pid: u32,
    path: Option<PathBuf>,
}

fn padloom_processes() -> Vec<Proc> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..end]);
            if is_padloom_name(&name) && e.th32ProcessID != std::process::id() {
                out.push(Proc { pid: e.th32ProcessID, path: process_path(e.th32ProcessID) });
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
    }
}

fn reg_get_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    unsafe {
        let (wk, wv) = (wide(key), wide(value));
        let mut size = 0u32;
        if RegGetValueW(root, PCWSTR(wk.as_ptr()), PCWSTR(wv.as_ptr()), RRF_RT_REG_SZ, None, None, Some(&mut size)) != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(root, PCWSTR(wk.as_ptr()), PCWSTR(wv.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn reg_set_values(key: &str, values: &[(&str, RegVal)]) -> Result<(), String> {
    unsafe {
        let wk = wide(key);
        let mut h = HKEY::default();
        let rc = RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(wk.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None);
        if rc != ERROR_SUCCESS {
            return Err(format!("Couldn't open registry key {key} ({})", rc.0));
        }
        for (name, val) in values {
            let wn = wide(name);
            let rc = match val {
                RegVal::Str(s) => {
                    let w = wide(s);
                    let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
                    RegSetValueExW(h, PCWSTR(wn.as_ptr()), None, REG_SZ, Some(bytes))
                }
                RegVal::Dword(d) => RegSetValueExW(h, PCWSTR(wn.as_ptr()), None, REG_DWORD, Some(&d.to_le_bytes())),
            };
            if rc != ERROR_SUCCESS {
                let _ = RegCloseKey(h);
                return Err(format!("Couldn't write registry value {name} ({})", rc.0));
            }
        }
        let _ = RegCloseKey(h);
        Ok(())
    }
}

fn reg_delete_value(key: &str, value: &str) {
    unsafe {
        let wk = wide(key);
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(wk.as_ptr()), None, KEY_SET_VALUE, &mut h) == ERROR_SUCCESS {
            let wv = wide(value);
            let _ = RegDeleteValueW(h, PCWSTR(wv.as_ptr()));
            let _ = RegCloseKey(h);
        }
    }
}

enum RegVal {
    Str(String),
    Dword(u32),
}

/// Path inside the first pair of quotes, or up to the first space.
fn command_exe(cmd: &str) -> Option<PathBuf> {
    let c = cmd.trim();
    let p = if let Some(rest) = c.strip_prefix('"') { rest.split('"').next()? } else { c.split(' ').next()? };
    (!p.is_empty()).then(|| PathBuf::from(p))
}

#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub version: String,
    pub running: bool,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub existing: Option<Found>,
    pub old_copies: Vec<Found>,
    pub startup_on: bool,
    pub desktop_exists: bool,
}

pub fn scan() -> Plan {
    let target = installed_exe();
    let procs: Vec<Proc> = padloom_processes().into_iter().filter(in_scope).collect();
    let running = |p: &Path| procs.iter().any(|x| x.path.as_deref().is_some_and(|pp| same_path(pp, p)));

    let mut candidates: Vec<PathBuf> = procs.iter().filter_map(|p| p.path.clone()).collect();
    let run_cmd = reg_get_string(HKEY_CURRENT_USER, RUN_KEY, &reg_name("Padloom"));
    if let Some(p) = run_cmd.as_deref().and_then(command_exe) {
        candidates.push(p);
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(s) = sandbox() {
        dirs.push(s.join("Downloads"));
    } else if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(d);
    }
    if sandbox().is_none() {
        dirs.extend(known_folder(&FOLDERID_Downloads));
        dirs.extend(known_folder(&FOLDERID_Desktop));
    }
    for d in dirs {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if is_padloom_name(&name) && e.path().is_file() {
                    candidates.push(e.path());
                }
            }
        }
    }

    let mut old: Vec<Found> = Vec::new();
    for c in candidates {
        if same_path(&c, &target) || old.iter().any(|f| same_path(&f.path, &c)) || !c.is_file() {
            continue;
        }
        if let Some(version) = padloom_version(&c) {
            old.push(Found { running: running(&c), path: c, version });
        }
    }
    let existing = target.is_file().then(|| Found { version: padloom_version(&target).unwrap_or_else(|| "unknown".into()), running: running(&target), path: target.clone() });
    Plan { existing, old_copies: old, startup_on: run_cmd.is_some(), desktop_exists: desktop_link().is_some_and(|p| p.exists()) }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub desktop: bool,
    pub startup: bool,
    pub launch: bool,
    pub remove_old: bool,
}

fn signal_quit() {
    unsafe {
        let name = wide(QUIT_EVENT);
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}

/// Asks running copies to quit (versions with the quit signal save and release keys), then ends stragglers.
/// In a sandbox only processes running from inside it are touched.
fn in_scope(p: &Proc) -> bool {
    match sandbox() {
        Some(s) => p.path.as_deref().is_some_and(|pp| pp.to_string_lossy().to_lowercase().starts_with(&s.to_string_lossy().to_lowercase())),
        None => true,
    }
}

fn scoped_processes() -> Vec<Proc> {
    padloom_processes().into_iter().filter(in_scope).collect()
}

fn close_running(log: &mut dyn FnMut(String)) {
    if scoped_processes().is_empty() {
        return;
    }
    log("Closing Padloom…".into());
    if sandbox().is_none() {
        signal_quit();
    }
    let start = Instant::now();
    while !scoped_processes().is_empty() && start.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(100));
    }
    for p in scoped_processes() {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, p.pid) {
                let _ = TerminateProcess(h, 0);
                WaitForSingleObject(h, 3000);
                let _ = CloseHandle(h);
            }
        }
    }
}

fn create_shortcut(lnk: &Path, target: &Path, args: &str, desc: &str) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("Shortcut: {e}"))?;
        let t = wide_path(target);
        link.SetPath(PCWSTR(t.as_ptr())).map_err(|e| e.to_string())?;
        let a = wide(args);
        link.SetArguments(PCWSTR(a.as_ptr())).map_err(|e| e.to_string())?;
        if let Some(dir) = target.parent() {
            let d = wide_path(dir);
            link.SetWorkingDirectory(PCWSTR(d.as_ptr())).map_err(|e| e.to_string())?;
        }
        link.SetIconLocation(PCWSTR(t.as_ptr()), 0).map_err(|e| e.to_string())?;
        let ds = wide(desc);
        link.SetDescription(PCWSTR(ds.as_ptr())).map_err(|e| e.to_string())?;
        let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        if let Some(parent) = lnk.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let l = wide_path(lnk);
        file.Save(PCWSTR(l.as_ptr()), true).map_err(|e| format!("Couldn't save {}: {e}", lnk.display()))
    }
}

fn write_payload(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let exe = dir.join("Padloom.exe");
    let staged = dir.join("Padloom.exe.new");
    let old = dir.join("Padloom.exe.old");
    std::fs::write(&staged, PAYLOAD).map_err(|e| format!("Couldn't write {}: {e}", staged.display()))?;
    let _ = std::fs::remove_file(&old);
    if exe.exists() {
        std::fs::rename(&exe, &old).map_err(|e| format!("Couldn't replace {}: {e}", exe.display()))?;
    }
    if let Err(e) = std::fs::rename(&staged, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Couldn't move the new version into place: {e}"));
    }
    let _ = std::fs::remove_file(&old);
    Ok(exe)
}

fn set_config_startup(on: bool) {
    let Some(appdata) = sandbox().map(|s| s.join("AppData").into_os_string()).or_else(|| std::env::var_os("APPDATA")) else { return };
    let path = PathBuf::from(appdata).join("Padloom").join("config.json");
    let mut v: serde_json::Value = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| serde_json::json!({}));
    if let Some(obj) = v.as_object_mut() {
        obj.insert("launch_at_startup".into(), serde_json::Value::Bool(on));
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(data) = serde_json::to_vec_pretty(&v) {
            let _ = std::fs::write(&path, data);
        }
    }
}

pub struct Report {
    pub exe: PathBuf,
    pub notes: Vec<String>,
}

pub fn install(plan: &Plan, opts: Options, log: &mut dyn FnMut(String)) -> Result<Report, String> {
    let mut notes = Vec::new();
    close_running(log);

    log("Installing Padloom…".into());
    let exe = write_payload(&install_dir())?;

    log("Creating shortcuts…".into());
    if let Some(l) = start_menu_link() {
        if let Err(e) = create_shortcut(&l, &exe, "", "Map game controllers to keyboard and mouse") {
            notes.push(e);
        }
    }
    if let Some(l) = desktop_link() {
        if opts.desktop {
            if let Err(e) = create_shortcut(&l, &exe, "", "Map game controllers to keyboard and mouse") {
                notes.push(e);
            }
        } else if l.exists() {
            let _ = std::fs::remove_file(&l);
        }
    }

    log("Registering with Windows…".into());
    let exe_s = exe.display().to_string();
    let dir_s = install_dir().display().to_string();
    reg_set_values(
        &reg_name(UNINSTALL_KEY),
        &[
            ("DisplayName", RegVal::Str("Padloom".into())),
            ("DisplayVersion", RegVal::Str(VERSION.into())),
            ("Publisher", RegVal::Str("cbevss".into())),
            ("DisplayIcon", RegVal::Str(format!("{exe_s},0"))),
            ("InstallLocation", RegVal::Str(dir_s)),
            ("UninstallString", RegVal::Str(format!("\"{exe_s}\" --uninstall"))),
            ("QuietUninstallString", RegVal::Str(format!("\"{exe_s}\" --uninstall --quiet"))),
            ("URLInfoAbout", RegVal::Str("https://github.com/cbevss/padloom".into())),
            ("NoModify", RegVal::Dword(1)),
            ("NoRepair", RegVal::Dword(1)),
            ("EstimatedSize", RegVal::Dword((PAYLOAD.len() / 1024) as u32)),
        ],
    )?;
    if opts.startup {
        reg_set_values(RUN_KEY, &[(&reg_name("Padloom"), RegVal::Str(format!("\"{exe_s}\" --minimized")))])?;
    } else {
        reg_delete_value(RUN_KEY, &reg_name("Padloom"));
    }
    set_config_startup(opts.startup);

    if opts.remove_old && !plan.old_copies.is_empty() {
        log("Removing old downloads…".into());
        for f in &plan.old_copies {
            match std::fs::remove_file(&f.path) {
                Ok(()) => {
                    let _ = std::fs::remove_file(f.path.with_extension("exe.old"));
                }
                Err(e) => notes.push(format!("Couldn't remove {}: {e}", f.path.display())),
            }
        }
    }

    if opts.launch && sandbox().is_none() {
        let _ = std::process::Command::new(&exe).spawn();
    }
    log("Done".into());
    Ok(Report { exe, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(is_padloom_name("Padloom.exe"));
        assert!(is_padloom_name("Padloom (1).exe"));
        assert!(!is_padloom_name("PadloomSetup.exe"));
        assert!(!is_padloom_name("padloom.txt"));
    }

    #[test]
    fn run_command_paths() {
        assert_eq!(command_exe("\"C:\\A B\\Padloom.exe\" --minimized"), Some(PathBuf::from("C:\\A B\\Padloom.exe")));
        assert_eq!(command_exe("C:\\x\\Padloom.exe --minimized"), Some(PathBuf::from("C:\\x\\Padloom.exe")));
    }
}
