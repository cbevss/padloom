//! Drives HidHide's command-line tool so games only see Padloom's virtual controller: while the
//! virtual controller is on, the real controllers Padloom reads are hidden from every other app
//! (Padloom itself stays allowed). Turning it off, or closing Padloom, switches hiding off again.
//! A marker file means a crash still gets cleaned up on the next start.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum HideState {
    #[default]
    Off,
    NotInstalled,
    Working,
    /// Hiding this many controllers.
    Hidden(usize),
    Failed(String),
}

fn cli() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Nefarius Software Solutions").join("HidHide");
    [base.join("HidHideCLI.exe"), base.join("x64").join("HidHideCLI.exe")].into_iter().find(|p| p.is_file())
}

fn marker() -> PathBuf {
    crate::storage::root().join("hidhide_on")
}

fn run(args: &[String]) -> Result<String, String> {
    let exe = cli().ok_or("HidHide isn't installed")?;
    let out = Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| format!("Couldn't run HidHide: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "HidHide refused the change. Close the HidHide app if it's open.".into() } else { err });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Reads "VID_054C&PID_0CE6" out of a device instance path.
fn vid_pid(path: &str) -> Option<(u16, u16)> {
    let up = path.to_ascii_uppercase();
    let hex = |key: &str| up.find(key).and_then(|i| up.get(i + key.len()..i + key.len() + 4)).and_then(|h| u16::from_str_radix(h, 16).ok());
    Some((hex("VID_")?, hex("PID_")?))
}

/// Device paths to hide for controllers with these IDs (HID path, plus the USB and XInput paths).
fn paths_for(json: &str, ids: &[(u16, u16)]) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    for c in v.as_array().into_iter().flatten() {
        for d in c["devices"].as_array().into_iter().flatten() {
            let p = d["deviceInstancePath"].as_str().unwrap_or_default();
            if vid_pid(p).is_some_and(|id| ids.contains(&id)) {
                for key in ["deviceInstancePath", "baseContainerDeviceInstancePath", "xusbDeviceInstancePath"] {
                    if let Some(s) = d[key].as_str().filter(|s| !s.is_empty()) {
                        if !out.iter().any(|x| x == s) {
                            out.push(s.to_string());
                        }
                    }
                }
            }
        }
    }
    out
}

fn hide(ids: &[(u16, u16)]) -> Result<usize, String> {
    let paths = paths_for(&run(&["--dev-gaming".into()])?, ids);
    let me = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
    let mut args = vec!["--inv-off".to_string(), "--app-reg".into(), me];
    for p in &paths {
        args.push("--dev-hide".into());
        args.push(p.clone());
    }
    args.push("--cloak-on".into());
    run(&args)?;
    let _ = std::fs::write(marker(), "");
    Ok(ids.iter().filter(|id| paths.iter().any(|p| vid_pid(p) == Some(**id))).count())
}

fn unhide() -> Result<(), String> {
    // Pass-through keeps HidHide's lists, so it's instant to turn back on.
    run(&["--cloak-off".into()])?;
    let _ = std::fs::remove_file(marker());
    Ok(())
}

/// Switches hiding off if Padloom left it on (e.g. after a crash).
pub fn cleanup_stale() {
    if marker().exists() {
        let _ = unhide();
    }
}

/// Keeps HidHide in step with the engine. Calls run on a background thread so polling never stalls.
#[derive(Default)]
pub struct Hider {
    pub state: Arc<Mutex<HideState>>,
    applied: Option<Vec<(u16, u16)>>,
}

impl Hider {
    /// `ids` is None when hiding should be off, else the real controllers to hide.
    pub fn sync(&mut self, ids: Option<Vec<(u16, u16)>>) {
        let ids = ids.map(|mut v| {
            v.sort();
            v.dedup();
            v
        });
        if ids == self.applied {
            return;
        }
        let was_on = self.applied.is_some();
        self.applied = ids.clone();
        let state = self.state.clone();
        let set = move |s: HideState| *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        if cli().is_none() {
            set(if ids.is_some() { HideState::NotInstalled } else { HideState::Off });
            return;
        }
        match ids {
            None if !was_on => set(HideState::Off),
            None => {
                set(HideState::Working);
                std::thread::spawn(move || set(match unhide() {
                    Ok(()) => HideState::Off,
                    Err(e) => HideState::Failed(e),
                }));
            }
            Some(ids) => {
                set(HideState::Working);
                std::thread::spawn(move || set(match hide(&ids) {
                    Ok(n) => HideState::Hidden(n),
                    Err(e) => HideState::Failed(e),
                }));
            }
        }
    }

    /// Switches hiding off before Padloom exits (waits for it).
    pub fn shutdown(&mut self) {
        if self.applied.take().is_some() && cli().is_some() {
            let _ = unhide();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_paths_for_matching_controllers() {
        // Device paths use backslashes, which JSON escapes as \\.
        let json = r#"[{"friendlyName":"DualSense","devices":[{"deviceInstancePath":"HID\\VID_054C&PID_0CE6&MI_03\\7&1","baseContainerDeviceInstancePath":"USB\\VID_054C&PID_0CE6\\5&2","xusbDeviceInstancePath":""}]},
            {"friendlyName":"Other","devices":[{"deviceInstancePath":"HID\\VID_1234&PID_5678\\1","baseContainerDeviceInstancePath":"","xusbDeviceInstancePath":""}]}]"#;
        let p = paths_for(json, &[(0x054C, 0x0CE6)]);
        assert_eq!(p, vec![r"HID\VID_054C&PID_0CE6&MI_03\7&1".to_string(), r"USB\VID_054C&PID_0CE6\5&2".to_string()]);
        assert_eq!(vid_pid(r"hid\vid_045e&pid_02ea\x"), Some((0x045E, 0x02EA)));
    }
}
