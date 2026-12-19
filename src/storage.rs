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

fn write_atomic(path: &PathBuf, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

pub fn load_config() -> Config {
    std::fs::read(root().join("config.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_config(c: &Config) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?;
    write_atomic(&root().join("config.json"), &data).map_err(|e| e.to_string())
}

pub fn load_scripts() -> Vec<crate::scripts::ScriptDef> {
    std::fs::read(root().join("scripts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_scripts(s: &[crate::scripts::ScriptDef]) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    write_atomic(&root().join("scripts.json"), &data).map_err(|e| e.to_string())
}

pub fn load_emulation() -> Vec<crate::emulation::EmuScript> {
    std::fs::read(root().join("emulation.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_emulation(s: &[crate::emulation::EmuScript]) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    write_atomic(&root().join("emulation.json"), &data).map_err(|e| e.to_string())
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
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
