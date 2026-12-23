//! Profiles and settings on disk: %APPDATA%\Padloom\{config.json, profiles\*.json}.

use crate::model::{Config, Profile};
use std::path::PathBuf;

pub fn root() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Padloom")
}

/// A profile file waiting to be imported (written by `--import`, picked up by the running window).
pub fn pending_import_path() -> PathBuf {
    root().join("pending_import.txt")
}

pub fn profiles_dir() -> PathBuf {
    root().join("profiles")
}

fn file_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "profile".into() } else { s }
}

pub(crate) fn write_atomic(path: &PathBuf, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

pub fn load_config() -> Config {
    let mut c: Config = std::fs::read(root().join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    c.migrate();
    c
}

pub fn save_config(c: &Config) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?;
    write_atomic(&root().join("config.json"), &data).map_err(|e| e.to_string())
}

pub fn load_scripts() -> Vec<crate::scripts::ScriptDef> {
    let mut list: Vec<crate::scripts::ScriptDef> = std::fs::read(root().join("scripts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.iter_mut().for_each(crate::scripts::ScriptDef::migrate);
    list
}

pub fn save_scripts(s: &[crate::scripts::ScriptDef]) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    write_atomic(&root().join("scripts.json"), &data).map_err(|e| e.to_string())
}

pub fn load_macros() -> Vec<crate::model::MacroDef> {
    std::fs::read(root().join("macros.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_macros(m: &[crate::model::MacroDef]) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?;
    write_atomic(&root().join("macros.json"), &data).map_err(|e| e.to_string())
}

pub fn load_profiles() -> Vec<Profile> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(profiles_dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Profile>(&b).map_err(|e| e.to_string())) {
                Ok(mut prof) => {
                    prof.normalize();
                    if prof.name.trim().is_empty() {
                        prof.name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Profile").to_string();
                    }
                    if !out.iter().any(|x: &Profile| x.name == prof.name) {
                        out.push(prof);
                    }
                }
                Err(err) => eprintln!("skipping {}: {err}", p.display()),
            }
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

pub fn save_profile(p: &Profile) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(p).map_err(|e| e.to_string())?;
    write_atomic(&profiles_dir().join(format!("{}.json", file_stem(&p.name))), &data).map_err(|e| e.to_string())
}

pub fn delete_profile(name: &str) -> Result<(), String> {
    let path = profiles_dir().join(format!("{}.json", file_stem(name)));
    note_deleted(name);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// The folder profiles are also kept in, if any: one a sync program carries to another PC.
static SYNC: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Sets the sync folder. An empty path turns it off.
pub fn set_sync(folder: &str) {
    let folder = folder.trim();
    *SYNC.lock().unwrap_or_else(|e| e.into_inner()) = (!folder.is_empty()).then(|| PathBuf::from(folder));
}

fn sync_dir() -> Option<PathBuf> {
    SYNC.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What a sync brought in from the other side.
#[derive(Default, Debug, PartialEq)]
pub struct Synced {
    /// Profiles that arrived or changed, read from their files.
    pub arrived: Vec<Profile>,
    /// Names of profiles deleted on another PC, now deleted here.
    pub gone: Vec<String>,
    /// How many of this PC's profiles were copied out.
    pub sent: usize,
}

fn modified(p: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Brings `local` and `shared` level: of each profile the newer copy wins, a profile on one side
/// only is copied to the other, and one deleted on another PC (it leaves a `.deleted` note in the
/// shared folder) is deleted here unless it has been changed here since.
pub fn sync_between(local: &std::path::Path, shared: &std::path::Path) -> Result<Synced, String> {
    std::fs::create_dir_all(shared).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(local).map_err(|e| e.to_string())?;
    let list = |dir: &std::path::Path, ext: &str| -> Vec<String> {
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|x| x.to_str()) == Some(ext)).filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(str::to_string)).collect()
    };
    let mut out = Synced::default();
    // Deleted elsewhere.
    for stem in list(shared, "deleted") {
        let (note, mine) = (shared.join(format!("{stem}.deleted")), local.join(format!("{stem}.json")));
        match (modified(&note), modified(&mine)) {
            (Some(at), Some(changed)) if changed <= at => {
                let name = std::fs::read(&mine).ok().and_then(|b| serde_json::from_slice::<Profile>(&b).ok()).map_or(stem.clone(), |p| p.name);
                std::fs::remove_file(&mine).map_err(|e| e.to_string())?;
                out.gone.push(name);
            }
            // Changed here after it was deleted there: it stays, and goes back out below.
            (Some(_), Some(_)) => {
                let _ = std::fs::remove_file(&note);
            }
            _ => {}
        }
    }
    let mut stems = list(local, "json");
    for s in list(shared, "json") {
        if !stems.contains(&s) {
            stems.push(s);
        }
    }
    for stem in stems {
        let (mine, theirs) = (local.join(format!("{stem}.json")), shared.join(format!("{stem}.json")));
        let (a, b) = (modified(&mine), modified(&theirs));
        let incoming = match (a, b) {
            (None, Some(_)) => !shared.join(format!("{stem}.deleted")).exists(),
            (Some(a), Some(b)) => b > a && std::fs::read(&mine).ok() != std::fs::read(&theirs).ok(),
            _ => false,
        };
        let outgoing = match (a, b) {
            (Some(_), None) => true,
            (Some(a), Some(b)) => a > b && std::fs::read(&mine).ok() != std::fs::read(&theirs).ok(),
            _ => false,
        };
        if incoming {
            let bytes = std::fs::read(&theirs).map_err(|e| e.to_string())?;
            // A file that isn't a profile (half-synced, or something else's) is left where it is.
            let Ok(mut p) = serde_json::from_slice::<Profile>(&bytes) else { continue };
            p.normalize();
            if p.name.trim().is_empty() {
                p.name = stem.clone();
            }
            write_atomic(&mine, &bytes).map_err(|e| e.to_string())?;
            out.arrived.push(p);
        } else if outgoing {
            let bytes = std::fs::read(&mine).map_err(|e| e.to_string())?;
            write_atomic(&theirs, &bytes).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(shared.join(format!("{stem}.deleted")));
            out.sent += 1;
        }
    }
    Ok(out)
}

/// Syncs the profiles with the sync folder, if one is set.
pub fn sync_profiles() -> Result<Synced, String> {
    match sync_dir() {
        Some(shared) => sync_between(&profiles_dir(), &shared),
        None => Ok(Synced::default()),
    }
}

/// Tells the sync folder a profile was deleted here, so other PCs delete it too.
pub fn note_deleted(name: &str) {
    if let Some(shared) = sync_dir() {
        let stem = file_stem(name);
        let _ = std::fs::remove_file(shared.join(format!("{stem}.json")));
        let _ = std::fs::write(shared.join(format!("{stem}.deleted")), b"");
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    fn folders(tag: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("padloom-sync-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        (base.join("local"), base.join("shared"))
    }

    fn put(dir: &std::path::Path, name: &str, rate: f32, age_secs: u64) {
        std::fs::create_dir_all(dir).unwrap();
        let p = Profile { name: name.into(), wheel_rate: rate, ..Default::default() };
        let path = dir.join(format!("{name}.json"));
        std::fs::write(&path, serde_json::to_vec(&p).unwrap()).unwrap();
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs)).unwrap();
    }

    fn rate(dir: &std::path::Path, name: &str) -> Option<f32> {
        std::fs::read(dir.join(format!("{name}.json"))).ok().and_then(|b| serde_json::from_slice::<Profile>(&b).ok()).map(|p| p.wheel_rate)
    }

    #[test]
    fn the_newer_copy_wins_and_lone_profiles_cross_over() {
        let (local, shared) = folders("newer");
        put(&local, "Mine", 1.0, 50);
        put(&shared, "Theirs", 2.0, 50);
        put(&local, "Both", 3.0, 100);
        put(&shared, "Both", 4.0, 10);
        put(&local, "Edited", 5.0, 10);
        put(&shared, "Edited", 6.0, 100);
        std::fs::write(shared.join("notes.json"), b"not a profile").unwrap();
        let got = sync_between(&local, &shared).unwrap();
        let mut arrived: Vec<&str> = got.arrived.iter().map(|p| p.name.as_str()).collect();
        arrived.sort();
        assert_eq!(arrived, ["Both", "Theirs"]);
        assert_eq!(got.sent, 2);
        assert_eq!([rate(&local, "Both"), rate(&shared, "Edited"), rate(&shared, "Mine"), rate(&local, "Theirs")], [Some(4.0), Some(5.0), Some(1.0), Some(2.0)]);
        assert!(!local.join("notes.json").exists());
        // Level now: a second look moves nothing.
        let again = sync_between(&local, &shared).unwrap();
        assert_eq!((again.arrived.len(), again.sent, again.gone.len()), (0, 0, 0));
        let _ = std::fs::remove_dir_all(local.parent().unwrap());
    }

    #[test]
    fn a_profile_deleted_elsewhere_goes_unless_changed_since() {
        let (local, shared) = folders("deleted");
        put(&local, "Old", 1.0, 100);
        put(&local, "Kept", 2.0, 0);
        std::fs::create_dir_all(&shared).unwrap();
        for name in ["Old", "Kept"] {
            let note = shared.join(format!("{name}.deleted"));
            std::fs::write(&note, b"").unwrap();
            std::fs::File::options().write(true).open(&note).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(50)).unwrap();
        }
        let got = sync_between(&local, &shared).unwrap();
        assert_eq!(got.gone, ["Old"]);
        assert!(!local.join("Old.json").exists() && !shared.join("Old.json").exists());
        assert_eq!(rate(&shared, "Kept"), Some(2.0));
        assert!(!shared.join("Kept.deleted").exists());
        let _ = std::fs::remove_dir_all(local.parent().unwrap());
    }
}
