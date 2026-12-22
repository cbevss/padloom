//! The `.padloom` profile file: one profile plus, optionally, the saved macros it uses,
//! the button setup and its auto-switch rules. Plain JSON so it diffs and survives hand edits.

use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const EXTENSION: &str = "padloom";
const FORMAT: &str = "padloom-profile";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PadloomFile {
    pub format: String,
    pub version: u32,
    pub app_version: String,
    pub profile: Profile,
    pub macros: Vec<MacroDef>,
    pub button_setup: Option<BTreeMap<String, u32>>,
    pub auto_rules: Vec<AutoRule>,
}

impl Default for PadloomFile {
    fn default() -> Self {
        // Empty format so JSON that is not ours fails the check in parse().
        Self { format: String::new(), version: VERSION, app_version: String::new(), profile: Profile::default(), macros: Vec::new(), button_setup: None, auto_rules: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Include {
    pub macros: bool,
    pub button_setup: bool,
    pub auto_rules: bool,
}

/// Every binding in a profile, for walking macro references.
pub fn bindings_mut(p: &mut Profile) -> Vec<&mut Binding> {
    let mut out = Vec::new();
    for set in &mut p.sets {
        out.extend(set.buttons.values_mut());
        for t in &mut set.triggers {
            out.push(&mut t.binding);
            out.push(&mut t.full_binding);
        }
        for s in &mut set.sticks {
            out.extend([&mut s.up, &mut s.down, &mut s.left, &mut s.right]);
            out.extend(s.radial.iter_mut());
        }
        out.extend(set.keys.values_mut());
    }
    out
}

/// How many of a profile's actions start a program. Worth saying when the profile came from
/// somebody else.
pub fn programs_run(p: &Profile) -> usize {
    let mut p = p.clone();
    bindings_mut(&mut p).into_iter().map(|b| b.actions.iter().chain(&b.hold_actions).chain(&b.double_actions).filter(|a| matches!(a, Action::Run { .. })).count()).sum()
}

/// Names of library macros the profile binds, in first-use order.
pub fn used_macro_names(p: &Profile) -> Vec<String> {
    let mut p = p.clone();
    let mut names: Vec<String> = Vec::new();
    for b in bindings_mut(&mut p) {
        for a in b.actions.iter().chain(&b.hold_actions) {
            if let Action::MacroRef { name } = a {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
    }
    names
}

pub fn export(p: &Profile, library: &[MacroDef], config: &Config, inc: Include, app_version: &str) -> String {
    let macros = if inc.macros { used_macro_names(p).iter().filter_map(|n| library.iter().find(|m| &m.name == n).cloned()).collect() } else { Vec::new() };
    let file = PadloomFile {
        format: FORMAT.into(),
        app_version: app_version.into(),
        profile: p.clone(),
        macros,
        button_setup: (inc.button_setup && !config.extra_codes.is_empty()).then(|| config.extra_codes.clone()),
        auto_rules: if inc.auto_rules { config.rules.iter().filter(|r| r.profile == p.name).cloned().collect() } else { Vec::new() },
        ..Default::default()
    };
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

pub fn parse(text: &str) -> Result<PadloomFile, String> {
    let f: PadloomFile = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("Not a valid .padloom file: {e}"))?;
    if f.format != FORMAT {
        return Err("Not a Padloom profile file".into());
    }
    if f.version > VERSION {
        return Err(format!("This file was made by a newer Padloom ({}). Update Padloom to open it.", f.app_version));
    }
    Ok(f)
}

/// Adds the file's macros to `library`. A same-named macro with identical steps is reused; a different
/// one is imported under a new name and the profile's bindings are pointed at it. Returns how many were added.
pub fn merge_macros(file: &mut PadloomFile, library: &mut Vec<MacroDef>) -> usize {
    let mut added = 0;
    for m in std::mem::take(&mut file.macros) {
        match library.iter().find(|x| x.name == m.name) {
            Some(x) if x.steps == m.steps && x.repeat == m.repeat => {}
            Some(_) => {
                let mut n = 2;
                let new_name = loop {
                    let candidate = format!("{} ({n})", m.name);
                    if !library.iter().any(|x| x.name == candidate) {
                        break candidate;
                    }
                    n += 1;
                };
                for b in bindings_mut(&mut file.profile) {
                    for a in b.actions.iter_mut().chain(b.hold_actions.iter_mut()) {
                        if let Action::MacroRef { name } = a {
                            if *name == m.name {
                                *name = new_name.clone();
                            }
                        }
                    }
                }
                library.push(MacroDef { name: new_name, ..m });
                added += 1;
            }
            None => {
                library.push(m);
                added += 1;
            }
        }
    }
    added
}

/// What a share code starts with.
pub const CODE_PREFIX: &str = "padloom:";
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// A profile's exported text as one line to paste to a friend: squeezed small, then written in
/// letters, digits, - and _ so chat apps leave it alone.
pub fn to_code(text: &str) -> String {
    let small = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9);
    let mut out = String::with_capacity(CODE_PREFIX.len() + small.len() * 4 / 3 + 4);
    out.push_str(CODE_PREFIX);
    for chunk in small.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..=chunk.len() {
            out.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
    }
    out
}

/// The exported text a share code stands for. None if it isn't one, or is damaged, or would
/// open out to something far bigger than any profile.
pub fn from_code(code: &str) -> Option<String> {
    let body = code.trim().strip_prefix(CODE_PREFIX)?;
    let mut bytes = Vec::with_capacity(body.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in body.bytes().filter(|c| !c.is_ascii_whitespace()) {
        acc = acc << 6 | B64.iter().position(|b| *b == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((acc >> bits) as u8);
        }
    }
    let text = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, 4 << 20).ok()?;
    String::from_utf8(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_with_ref(name: &str) -> Profile {
        let mut p = Profile { name: "Test".into(), ..Default::default() };
        p.sets[0].buttons.insert(Btn::A, Binding { actions: vec![Action::MacroRef { name: name.into() }], ..Default::default() });
        p
    }

    #[test]
    fn round_trips_with_everything() {
        let p = profile_with_ref("Hello");
        let lib = vec![MacroDef { name: "Hello".into(), steps: vec![MacroStep::Tap { vk: 0x41 }], repeat: 1, hotkey: None }, MacroDef { name: "Unused".into(), ..Default::default() }];
        let mut cfg = Config::default();
        cfg.extra_codes.insert("Mode".into(), 7);
        cfg.rules.push(AutoRule { exe: "game.exe".into(), profile: "Test".into() });
        cfg.rules.push(AutoRule { exe: "other.exe".into(), profile: "Other".into() });
        let text = export(&p, &lib, &cfg, Include { macros: true, button_setup: true, auto_rules: true }, "1.6.0");
        let f = parse(&text).unwrap();
        assert_eq!(f.profile, p);
        assert_eq!(f.macros.len(), 1, "only the macros the profile uses");
        assert_eq!(f.button_setup.unwrap().get("Mode"), Some(&7));
        assert_eq!(f.auto_rules, vec![AutoRule { exe: "game.exe".into(), profile: "Test".into() }]);
    }

    #[test]
    fn options_leave_things_out() {
        let p = profile_with_ref("Hello");
        let lib = vec![MacroDef { name: "Hello".into(), ..Default::default() }];
        let text = export(&p, &lib, &Config::default(), Include { macros: false, button_setup: false, auto_rules: false }, "1.6.0");
        let f = parse(&text).unwrap();
        assert!(f.macros.is_empty() && f.button_setup.is_none() && f.auto_rules.is_empty());
    }

    #[test]
    fn conflicting_macro_is_renamed_and_rebound() {
        let mut f = PadloomFile { profile: profile_with_ref("Hello"), macros: vec![MacroDef { name: "Hello".into(), steps: vec![MacroStep::Tap { vk: 0x42 }], repeat: 1, hotkey: None }], ..Default::default() };
        let mut lib = vec![MacroDef { name: "Hello".into(), steps: vec![MacroStep::Tap { vk: 0x41 }], repeat: 1, hotkey: None }];
        assert_eq!(merge_macros(&mut f, &mut lib), 1);
        assert_eq!(lib[1].name, "Hello (2)");
        assert_eq!(used_macro_names(&f.profile), vec!["Hello (2)".to_string()]);
    }

    #[test]
    fn identical_macro_is_reused() {
        let m = MacroDef { name: "Hello".into(), steps: vec![MacroStep::Tap { vk: 0x41 }], repeat: 1, hotkey: None };
        let mut f = PadloomFile { profile: profile_with_ref("Hello"), macros: vec![m.clone()], ..Default::default() };
        let mut lib = vec![m];
        assert_eq!(merge_macros(&mut f, &mut lib), 0);
        assert_eq!(lib.len(), 1);
    }

    #[test]
    fn rejects_other_json_and_newer_versions() {
        assert!(parse("{\"hello\":1}").is_err());
        assert!(parse("{\"format\":\"padloom-profile\",\"version\":99}").is_err());
    }

    #[test]
    fn a_share_code_comes_back_as_the_text_it_was_made_from() {
        for text in ["", "a", "ab", "abc", "{\"format\":\"padloom\",\"name\":\"Caf\u{e9} \u{1F3AE}\"}", &"profile ".repeat(4000)] {
            let code = to_code(text);
            assert!(code.starts_with(CODE_PREFIX) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b)), "{code}");
            assert_eq!(from_code(&code).as_deref(), Some(text));
            // Chat apps add spaces and line breaks; those don't matter.
            let broken: String = code.chars().enumerate().flat_map(|(i, c)| if i % 40 == 39 { vec![c, '\n'] } else { vec![c] }).collect();
            assert_eq!(from_code(&format!("  {broken}  ")).as_deref(), Some(text));
        }
        assert!(to_code(&"profile ".repeat(4000)).len() < 400, "repeats squeeze down");
        assert_eq!(from_code("not a code"), None);
        assert_eq!(from_code("padloom:!!!!"), None);
        assert_eq!(from_code("padloom:AAAA"), None);
    }
}
