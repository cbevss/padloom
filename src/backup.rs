//! Everything Padloom keeps, in one file: settings, profiles, macros and scripts. For moving to a
//! new PC or going back after a mistake. Restoring puts every one of those files back as it was.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    pub app_version: String,
    /// Each file's place under Padloom's folder ("config.json", "profiles/Shooter.json") and its text.
    pub files: BTreeMap<String, String>,
}

/// The files that are a person's own settings. Logs, what the battery last read and the like stay out.
fn wanted(name: &str) -> bool {
    matches!(name, "config.json" | "macros.json" | "scripts.json" | "overlay.json" | "battery-dock.json")
}

/// A name inside a backup that may be written back: one of the files above, or a profile.
fn safe(name: &str) -> bool {
    let profile = name.strip_prefix("profiles/").is_some_and(|f| f.ends_with(".json") && !f.is_empty() && !f.contains(['/', '\\', ':']) && !f.contains(".."));
    wanted(name) || profile
}

/// Reads Padloom's folder into a backup's text.
pub fn make(app_version: &str) -> Result<String, String> {
    make_from(&crate::storage::root(), app_version)
}

fn make_from(root: &std::path::Path, app_version: &str) -> Result<String, String> {
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if wanted(&name) {
            if let Ok(text) = std::fs::read_to_string(entry.path()) {
                files.insert(name, text);
            }
        }
    }
    for entry in std::fs::read_dir(root.join("profiles")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".json") {
            if let Ok(text) = std::fs::read_to_string(entry.path()) {
                files.insert(format!("profiles/{name}"), text);
            }
        }
    }
    if !files.contains_key("config.json") {
        return Err("There are no settings to back up yet.".into());
    }
    serde_json::to_string(&Backup { format: "padloom-backup".into(), version: 1, app_version: app_version.into(), files }).map_err(|e| e.to_string())
}

/// What a backup holds, for saying so before it is restored.
pub fn parse(text: &str) -> Result<Backup, String> {
    let b: Backup = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "That isn't a Padloom backup.".to_string())?;
    if b.format != "padloom-backup" || !b.files.contains_key("config.json") {
        return Err("That isn't a Padloom backup.".into());
    }
    if b.version > 1 {
        return Err("That backup was made by a newer Padloom. Update Padloom, then restore it.".into());
    }
    // Every file must still be what Padloom can read, or it would start with nothing.
    if serde_json::from_str::<crate::model::Config>(&b.files["config.json"]).is_err() {
        return Err("The settings in that backup can't be read.".into());
    }
    Ok(b)
}

/// Puts a backup's files back, replacing what is there. Profiles that aren't in the backup go.
/// Returns how many profiles were restored.
pub fn restore(b: &Backup) -> Result<usize, String> {
    restore_to(&crate::storage::root(), b)
}

fn restore_to(root: &std::path::Path, b: &Backup) -> Result<usize, String> {
    let dir = root.join("profiles");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().ends_with(".json") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let mut profiles = 0;
    for (name, text) in b.files.iter().filter(|(n, _)| safe(n)) {
        crate::storage::write_atomic(&root.join(name), text.as_bytes()).map_err(|e| format!("{name}: {e}"))?;
        profiles += usize::from(name.starts_with("profiles/"));
    }
    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_padlooms_own_files_can_be_written_back() {
        assert!(safe("config.json") && safe("profiles/Shooter.json") && safe("macros.json"));
        for bad in ["../evil.json", "profiles/../config.json", "profiles/a/b.json", "profiles\\\\x.json", "padloom.log", "profiles/x.exe", "C:/x.json", "profiles/C:x.json"] {
            assert!(!safe(bad), "{bad}");
        }
    }

    #[test]
    fn a_backup_puts_everything_back_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("padloom-backup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("profiles")).unwrap();
        std::fs::write(dir.join("config.json"), r#"{"active_profile":"A"}"#).unwrap();
        std::fs::write(dir.join("macros.json"), "[]").unwrap();
        std::fs::write(dir.join("padloom.log"), "a log").unwrap();
        std::fs::write(dir.join("profiles").join("A.json"), r#"{"name":"A"}"#).unwrap();
        let text = make_from(&dir, "1.2.3").unwrap();
        let mut backup = parse(&text).unwrap();
        assert_eq!(backup.files.keys().map(String::as_str).collect::<Vec<_>>(), ["config.json", "macros.json", "profiles/A.json"]);
        // Things change afterwards, and the backup itself carries a file it shouldn't.
        std::fs::write(dir.join("config.json"), r#"{"active_profile":"B"}"#).unwrap();
        std::fs::write(dir.join("profiles").join("B.json"), r#"{"name":"B"}"#).unwrap();
        std::fs::remove_file(dir.join("profiles").join("A.json")).unwrap();
        backup.files.insert("../outside.json".into(), "{}".into());
        assert_eq!(restore_to(&dir, &backup), Ok(1));
        assert_eq!(std::fs::read_to_string(dir.join("config.json")).unwrap(), r#"{"active_profile":"A"}"#);
        assert!(dir.join("profiles").join("A.json").exists() && !dir.join("profiles").join("B.json").exists());
        assert!(!dir.parent().unwrap().join("outside.json").exists());
        assert_eq!(std::fs::read_to_string(dir.join("padloom.log")).unwrap(), "a log");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_must_be_one_padloom_can_read() {
        assert!(parse("{}").is_err());
        assert!(parse(r#"{"format":"padloom-backup","version":1,"app_version":"1","files":{"config.json":"not json"}}"#).is_err());
        assert!(parse(r#"{"format":"padloom-backup","version":2,"app_version":"9","files":{"config.json":"{}"}}"#).is_err());
        let b = parse(r#"{"format":"padloom-backup","version":1,"app_version":"1","files":{"config.json":"{}","profiles/A.json":"{}"}}"#).unwrap();
        assert_eq!(b.files.len(), 2);
    }
}
