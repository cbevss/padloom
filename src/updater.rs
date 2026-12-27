//! Self-update from GitHub Releases. A release must carry `Padloom.exe`; it is verified against the SHA-256 GitHub publishes for it (or a `Padloom.exe.sha256` file on older releases);
//! the download is refused unless its SHA-256 matches.

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const REPO: &str = "cbevss/padloom";
const EXE_ASSET: &str = "Padloom.exe";
const SHA_ASSET: &str = "Padloom.exe.sha256";

pub fn current_version() -> &'static str {
    option_env!("PADLOOM_VERSION_OVERRIDE").unwrap_or(env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub exe_url: String,
    pub sha_url: String,
    pub page_url: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Installing(String),
    Failed(String),
}

pub type SharedUpdate = Arc<Mutex<UpdateState>>;

pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    match (parse_version(remote), parse_version(local)) {
        (Some(r), Some(l)) => r > l,
        _ => false,
    }
}

/// Uses Windows' TLS stack (SChannel) so certificates trusted by the system store are honored.
pub(crate) fn agent() -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| tf!("TLS setup failed: {e}"))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .user_agent("Padloom-Updater")
        .build())
}

/// Opens a file on the web to be read as it comes in, however long that takes, as long as
/// something keeps coming.
pub(crate) fn stream(url: &str) -> Result<impl Read, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| tf!("TLS setup failed: {e}"))?;
    let agent = ureq::AgentBuilder::new().tls_connector(Arc::new(tls)).timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(60)).user_agent("Padloom-Updater").build();
    Ok(agent.get(url).call().map_err(|e| tf!("Download failed: {e}"))?.into_reader())
}

/// Brings a file from the web onto the disk, however large it is and however long that takes, as
/// long as something keeps coming. Says its SHA-256.
fn fetch(url: &str, to: &Path) -> Result<String, String> {
    let mut from = stream(url)?;
    let unwritten = |e: std::io::Error| tf!("Can't write next to {}: {e}", to.with_extension("").display());
    let mut file = std::fs::File::create(to).map_err(unwritten)?;
    let (mut hash, mut part) = (Sha256::new(), vec![0; 256 * 1024]);
    loop {
        match from.read(&mut part) {
            Ok(0) => break,
            Ok(n) => {
                hash.update(&part[..n]);
                file.write_all(&part[..n]).map_err(unwritten)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(tf!("Download failed: {e}")),
        }
    }
    file.sync_all().map_err(unwritten)?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn check() -> Result<Option<UpdateInfo>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let resp = agent()?.get(&url).set("Accept", "application/vnd.github+json").call();
    let json: serde_json::Value = match resp {
        Ok(r) => r.into_json().map_err(|e| tf!("Bad response from GitHub: {e}"))?,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(tf!("Update check failed: {e}")),
    };
    let tag = json["tag_name"].as_str().ok_or("Release has no tag")?;
    if !is_newer(tag, current_version()) {
        return Ok(None);
    }
    let assets = json["assets"].as_array().ok_or("Release has no assets")?;
    let find = |name: &str| {
        assets.iter().find(|a| a["name"].as_str() == Some(name)).and_then(|a| a["browser_download_url"].as_str()).map(str::to_string)
    };
    let Some(exe_url) = find(EXE_ASSET) else {
        return Err(tf!("Release {tag} is missing {EXE_ASSET}"));
    };
    // GitHub publishes a SHA-256 for every release file; older releases also had a .sha256 file.
    let digest = assets
        .iter()
        .find(|a| a["name"].as_str() == Some(EXE_ASSET))
        .and_then(|a| a["digest"].as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .and_then(parse_sha_file);
    let sha_url = match (&digest, find(SHA_ASSET)) {
        (Some(d), _) => format!("sha256:{d}"),
        (None, Some(u)) => u,
        (None, None) => return Err(tf!("Release {tag} has no checksum for {EXE_ASSET}")),
    };
    Ok(Some(UpdateInfo {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        exe_url,
        sha_url,
        page_url: json["html_url"].as_str().unwrap_or_default().to_string(),
    }))
}

pub(crate) fn download(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let resp = agent()?.get(url).call().map_err(|e| tf!("Download failed: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader().take(limit + 1).read_to_end(&mut buf).map_err(|e| tf!("Download failed: {e}"))?;
    if buf.len() as u64 > limit {
        return Err("Download is larger than expected".into());
    }
    Ok(buf)
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Accepts "hash", "hash  Padloom.exe" or "hash *Padloom.exe".
pub fn parse_sha_file(text: &str) -> Option<String> {
    let first = text.split_whitespace().next()?.trim_start_matches('\u{feff}').to_lowercase();
    (first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit())).then_some(first)
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

/// Downloads, verifies and swaps in the new exe. The running exe is renamed to `.exe.old` (Windows allows
/// renaming a running image) and removed on the next start.
pub fn install(info: &UpdateInfo) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let expected = match info.sha_url.strip_prefix("sha256:") {
        Some(hex) => parse_sha_file(hex).ok_or("Checksum from GitHub is malformed")?,
        None => {
            let sha_text = String::from_utf8(download(&info.sha_url, 4096)?).map_err(|_| "Checksum file is not text")?;
            parse_sha_file(&sha_text).ok_or("Checksum file is malformed")?
        }
    };
    let staged = exe.with_extension("exe.new");
    if let Err(e) = fetched(&info.exe_url, &staged, &expected) {
        let _ = std::fs::remove_file(&staged);
        return Err(e);
    }
    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        tf!("Can't replace the running exe: {e}")
    })?;
    if let Err(e) = std::fs::rename(&staged, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&staged);
        return Err(tf!("Can't move the new exe into place: {e}"));
    }
    Ok(exe)
}

/// The new version next to the one that runs, once it is what GitHub says was published.
fn fetched(url: &str, staged: &Path, expected: &str) -> Result<(), String> {
    let actual = fetch(url, staged)?;
    if actual != expected {
        return Err(tf!("Checksum mismatch (expected {expected}, got {actual}); update refused"));
    }
    let mut first = [0; 2];
    let read = std::fs::File::open(staged).and_then(|mut f| f.read_exact(&mut first));
    if read.is_err() || &first != b"MZ" {
        return Err("Downloaded file is not a Windows executable".into());
    }
    Ok(())
}

pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
        let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    }
}

/// Starts the new exe, which waits for this process to exit before taking the single-instance lock.
pub fn relaunch(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe)
        .arg("--wait-pid")
        .arg(std::process::id().to_string())
        .spawn()
        .map(|_| ())
        .map_err(|e| tf!("Couldn't start the new version: {e}"))
}

/// How often to look for a new release.
pub const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);

/// Checks shortly after start, then every 15 minutes.
pub fn spawn_checker(state: SharedUpdate, ctx: eframe::egui::Context) {
    std::thread::Builder::new()
        .name("padloom-updater".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            loop {
                // An update already on offer is looked at again too: a newer release may have come
                // out since, and the offer must be for that one, not the one first seen.
                let now = state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                match now {
                    UpdateState::Installing(_) => {}
                    UpdateState::Available(seen) => {
                        let latest = latest_of(seen.clone());
                        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                        if latest != seen && *s == UpdateState::Available(seen) {
                            tell(&latest);
                            *s = UpdateState::Available(latest);
                            crate::ui::wake(&ctx);
                        }
                    }
                    _ => {
                        run_check(&state);
                        crate::ui::wake(&ctx);
                    }
                }
                std::thread::sleep(CHECK_EVERY);
            }
        })
        .ok();
}

/// The newest release there is now, given one found earlier: that one unless a newer has come
/// out since (or the check can't be made). Asked just before installing, so someone several
/// versions behind updates once, to the latest.
pub fn latest_of(seen: UpdateInfo) -> UpdateInfo {
    match check() {
        Ok(Some(now)) if is_newer(&now.version, &seen.version) => now,
        _ => seen,
    }
}

/// A note over the game, for those who want one.
fn tell(info: &UpdateInfo) {
    use crate::siege::notes;
    notes::tell(notes::About::Update, crate::tf!("Padloom {} is out", info.version), crate::lang::tr("Install it from Padloom's own window."));
}

pub fn run_check(state: &SharedUpdate) {
    *state.lock().unwrap_or_else(|e| e.into_inner()) = UpdateState::Checking;
    let next = match check() {
        Ok(Some(info)) => {
            tell(&info);
            UpdateState::Available(info)
        }
        Ok(None) => UpdateState::UpToDate,
        Err(e) => UpdateState::Failed(e),
    };
    *state.lock().unwrap_or_else(|e| e.into_inner()) = next;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v1.2.0", "1.1.9"));
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(!is_newer("v1.1.0", "1.1.0"));
        assert!(!is_newer("v1.0.9", "1.1.0"));
        assert!(!is_newer("garbage", "1.0.0"));
        assert_eq!(parse_version("v2.3.4-beta"), Some((2, 3, 4)));
    }

    /// Serves one file on this PC: "MZ" and then so many megabytes. Says where.
    fn serve(megabytes: usize) -> String {
        let on = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/Padloom.exe", on.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut c, _) = on.accept().unwrap();
            let (mut asked, mut byte) = (Vec::new(), [0]);
            while !asked.ends_with(b"\r\n\r\n") && c.read(&mut byte).is_ok_and(|n| n == 1) {
                asked.push(byte[0]);
            }
            let part = vec![7_u8; 1 << 20];
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\nMZ", 2 + megabytes * part.len());
            (0..megabytes).for_each(|_| drop(c.write_all(&part)));
            // Hanging up before all of it is read would cut the end off.
            let _ = c.read(&mut byte);
        });
        at
    }

    /// v2.18.0 and v2.19.0 couldn't be installed from within Padloom, because everything over 64 MB
    /// was refused.
    #[test]
    fn an_update_may_be_any_size() {
        let to = std::env::temp_dir().join(format!("padloom-update-{}.new", std::process::id()));
        let right = "a36d4634eda87db747c67a96001fdc3ec8d0695f82061fcb14ab955dc90a0a0d";
        assert_eq!(fetched(&serve(65), &to, right), Ok(()));
        assert_eq!(std::fs::metadata(&to).unwrap().len(), 2 + (65 << 20));
        // But never one that isn't the one that was published.
        assert!(fetched(&serve(1), &to, right).unwrap_err().contains(right));
        std::fs::remove_file(&to).unwrap();
    }

    #[test]
    fn sha_file_formats() {
        let h = "a".repeat(64);
        assert_eq!(parse_sha_file(&format!("{h}  Padloom.exe\n")), Some(h.clone()));
        assert_eq!(parse_sha_file(&format!("{}", h.to_uppercase())), Some(h.clone()));
        assert_eq!(parse_sha_file("nothex"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
