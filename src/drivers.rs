//! Installs the two drivers the virtual controller needs: ViGEmBus (creates the virtual pads) and
//! HidHide (hides the real controller from games). Both come from their official GitHub releases,
//! are checked against GitHub's SHA-256, and run silently behind one Windows admin prompt.

use crate::updater::{agent, download, parse_sha_file, sha256_hex};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LIMIT: u64 = 64 * 1024 * 1024;

struct Driver {
    name: &'static str,
    service: &'static str,
    repo: &'static str,
}

const DRIVERS: [Driver; 2] = [
    Driver { name: "ViGEmBus", service: "ViGEmBus", repo: "nefarius/ViGEmBus" },
    Driver { name: "HidHide", service: "HidHide", repo: "nefarius/HidHide" },
];

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    Idle,
    Working(String),
    Done,
    Failed(String),
}

pub type Shared = Arc<Mutex<Progress>>;

fn installed(service: &str) -> bool {
    Command::new("sc.exe")
        .args(["query", service])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// (ViGEmBus installed, HidHide installed).
pub fn status() -> (bool, bool) {
    (installed(DRIVERS[0].service), installed(DRIVERS[1].service))
}

/// Finds the latest release's 64-bit installer and its SHA-256.
fn latest(d: &Driver) -> Result<(String, String, String), String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", d.repo);
    let json: serde_json::Value = agent()?
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Couldn't reach GitHub for {}: {e}", d.name))?
        .into_json()
        .map_err(|e| format!("Bad response for {}: {e}", d.name))?;
    let assets = json["assets"].as_array().ok_or(format!("{} release has no files", d.name))?;
    let pick = assets
        .iter()
        .filter(|a| a["name"].as_str().is_some_and(|n| n.to_ascii_lowercase().ends_with(".exe")))
        .max_by_key(|a| a["name"].as_str().is_some_and(|n| n.contains("x64")) as u8)
        .ok_or(format!("{} release has no installer", d.name))?;
    let name = pick["name"].as_str().unwrap_or_default().to_string();
    let link = pick["browser_download_url"].as_str().ok_or(format!("{} installer has no link", d.name))?.to_string();
    let sha = pick["digest"]
        .as_str()
        .and_then(|x| x.strip_prefix("sha256:"))
        .and_then(parse_sha_file)
        .ok_or(format!("{} installer has no checksum", d.name))?;
    Ok((name, link, sha))
}

fn run(state: &Shared) -> Result<(), String> {
    let set = |m: String| *state.lock().unwrap_or_else(|e| e.into_inner()) = Progress::Working(m);
    let dir = std::env::temp_dir().join("PadloomDrivers");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make a temp folder: {e}"))?;
    let mut files = Vec::new();
    for d in DRIVERS.iter().filter(|d| !installed(d.service)) {
        set(format!("Downloading {}…", d.name));
        let (name, link, sha) = latest(d)?;
        let data = download(&link, LIMIT)?;
        if sha256_hex(&data) != sha {
            return Err(format!("{} download didn't match its checksum", d.name));
        }
        let path = dir.join(&name);
        std::fs::write(&path, data).map_err(|e| format!("Couldn't save {}: {e}", d.name))?;
        files.push(path);
    }
    if files.is_empty() {
        return Ok(());
    }
    set("Waiting for Windows to allow the install…".into());
    // One elevated script runs every installer silently, so there's a single admin prompt.
    let mut script = String::from("$code = 0\n");
    for f in &files {
        let p = f.display().to_string().replace('\'', "''");
        script += &format!("$p = Start-Process -FilePath '{p}' -ArgumentList '/quiet','/norestart' -Wait -PassThru\nif ($p.ExitCode -ne 0 -and $p.ExitCode -ne 3010) {{ $code = $p.ExitCode }}\n");
    }
    script += "exit $code\n";
    let ps1 = dir.join("install.ps1");
    std::fs::write(&ps1, script).map_err(|e| format!("Couldn't write the install script: {e}"))?;
    let ps1 = ps1.display().to_string().replace('\'', "''");
    let outer = format!(
        "try {{ $p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','\"{ps1}\"'; exit $p.ExitCode }} catch {{ exit 1223 }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &outer])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Couldn't start the installer: {e}"))?;
    let _ = std::fs::remove_dir_all(&dir);
    match out.code() {
        Some(0) => Ok(()),
        Some(1223) => Err("The admin prompt was cancelled.".into()),
        Some(c) => Err(format!("An installer failed (code {c}).")),
        None => Err("The installer stopped unexpectedly.".into()),
    }
}

/// Downloads and installs whatever is missing on a background thread.
pub fn install(state: Shared, ctx: eframe::egui::Context) {
    *state.lock().unwrap_or_else(|e| e.into_inner()) = Progress::Working("Starting…".into());
    std::thread::spawn(move || {
        let r = run(&state);
        *state.lock().unwrap_or_else(|e| e.into_inner()) = match r {
            Ok(()) => Progress::Done,
            Err(e) => Progress::Failed(e),
        };
        ctx.request_repaint();
    });
}
