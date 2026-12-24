//! The games installed on this PC, and a starter profile for each kind of game. Games are found
//! by reading the lists Steam and the Epic Games launcher keep on disk: nothing is started and
//! no game's own files are opened.

use crate::model::{Action, Binding, Btn, Profile, StickMode};
use std::path::{Path, PathBuf};

/// How a kind of game is played on keyboard and mouse, which a starter profile follows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Shooter,
    Action,
    Driving,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Shooter => "Shooter",
            Kind::Action => "Action",
            Kind::Driving => "Driving",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Kind::Shooter => "Left stick walks with W A S D, right stick aims the mouse, R2 fires and L2 aims. A jumps, B crouches, X reloads, Y uses, the bumpers are Q and G, clicking the sticks sprints and melees, and the D-pad picks weapons 1 to 4.",
            Kind::Action => "Left stick walks with W A S D, right stick turns the camera, R2 and L2 are the mouse buttons. A jumps, B crouches, X uses, Y is F, the bumpers are Q and R, clicking the left stick sprints, and the D-pad is 1 to 4.",
            Kind::Driving => "The left stick steers with A and D, R2 is the throttle (W) and L2 the brake (S). A is the handbrake, B shifts up, X shifts down, Y resets, and the right stick looks around.",
        }
    }
}

/// A game found on this PC.
#[derive(Clone, PartialEq, Debug)]
pub struct Game {
    pub name: String,
    /// Its program's file name, when it is known: an auto-switch rule needs it.
    pub exe: Option<String>,
    pub kind: Kind,
}

/// Games Padloom knows something about: a word in the name, its kind, and its program.
const KNOWN: &[(&str, Kind, &str)] = &[
    ("counter-strike 2", Kind::Shooter, "cs2.exe"),
    ("rainbow six", Kind::Shooter, "RainbowSix.exe"),
    ("apex legends", Kind::Shooter, "r5apex.exe"),
    ("pubg", Kind::Shooter, "TslGame.exe"),
    ("team fortress 2", Kind::Shooter, "tf_win64.exe"),
    ("left 4 dead 2", Kind::Shooter, "left4dead2.exe"),
    ("destiny 2", Kind::Shooter, "destiny2.exe"),
    ("cyberpunk 2077", Kind::Shooter, "Cyberpunk2077.exe"),
    ("fortnite", Kind::Shooter, "FortniteClient-Win64-Shipping.exe"),
    ("valorant", Kind::Shooter, "VALORANT-Win64-Shipping.exe"),
    ("overwatch", Kind::Shooter, "Overwatch.exe"),
    ("call of duty", Kind::Shooter, ""),
    ("battlefield", Kind::Shooter, ""),
    ("halo", Kind::Shooter, ""),
    ("doom", Kind::Shooter, ""),
    ("half-life", Kind::Shooter, ""),
    ("borderlands", Kind::Shooter, ""),
    ("payday", Kind::Shooter, ""),
    ("deep rock galactic", Kind::Shooter, "FSD-Win64-Shipping.exe"),
    ("the finals", Kind::Shooter, ""),
    ("marvel rivals", Kind::Shooter, ""),
    ("escape from tarkov", Kind::Shooter, ""),
    ("rust", Kind::Shooter, "RustClient.exe"),
    ("rocket league", Kind::Driving, "RocketLeague.exe"),
    ("forza", Kind::Driving, ""),
    ("assetto corsa", Kind::Driving, ""),
    ("euro truck", Kind::Driving, ""),
    ("american truck", Kind::Driving, ""),
    ("beamng", Kind::Driving, ""),
    ("need for speed", Kind::Driving, ""),
    ("dirt rally", Kind::Driving, ""),
    ("wreckfest", Kind::Driving, ""),
    ("snowrunner", Kind::Driving, ""),
    ("grand theft auto v", Kind::Action, "GTA5.exe"),
    ("skyrim special edition", Kind::Action, "SkyrimSE.exe"),
    ("elden ring", Kind::Action, "eldenring.exe"),
    ("the witcher 3", Kind::Action, "witcher3.exe"),
    ("valheim", Kind::Action, "valheim.exe"),
    ("terraria", Kind::Action, "Terraria.exe"),
    ("stardew valley", Kind::Action, "Stardew Valley.exe"),
    ("palworld", Kind::Action, "Palworld-Win64-Shipping.exe"),
];

/// Things Steam lists beside games that are not games.
const NOT_GAMES: &[&str] = &["redistributable", "proton", "steam linux runtime", "steamvr", "steamworks", "dedicated server", "wallpaper engine", "soundtrack"];

/// What is known about a game from its name: its kind, and its program if that is known.
pub fn known(name: &str) -> (Kind, Option<String>) {
    let lower = name.to_lowercase();
    // A whole word, so "Rust" is the game and "Trust" isn't.
    let has = |word: &str| lower.match_indices(word).any(|(i, _)| {
        let before = lower[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after = lower[i + word.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
        before && after
    });
    match KNOWN.iter().find(|(word, _, _)| has(word)) {
        Some((_, kind, exe)) => (*kind, (!exe.is_empty()).then(|| exe.to_string())),
        None => (Kind::Action, None),
    }
}

/// The pieces of text in quotes on a line of one of Steam's files: `"name"  "Rust"` gives name and Rust.
fn quoted(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars();
    while chars.by_ref().any(|c| c == '"') {
        let mut text = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => text.extend(chars.next()),
                c => text.push(c),
            }
        }
        out.push(text);
    }
    out
}

/// The value written beside a name in one of Steam's files.
fn value(text: &str, name: &str) -> Option<String> {
    text.lines().map(quoted).find(|q| q.len() == 2 && q[0].eq_ignore_ascii_case(name)).map(|mut q| q.remove(1))
}

/// The folders Steam keeps games in, from its list of them.
fn steam_folders(list: &str) -> Vec<PathBuf> {
    list.lines().map(quoted).filter(|q| q.len() == 2 && q[0].eq_ignore_ascii_case("path")).map(|q| PathBuf::from(&q[1])).collect()
}

pub fn steam_root() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let mut buf = [0u16; 520];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide("Software\\Valve\\Steam").as_ptr(), wide("SteamPath").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) } == 0;
    let found = ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)])));
    found.or_else(|| std::env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Steam"))).filter(|p| p.is_dir())
}

/// What Steam wrote down about each game it has on this PC.
fn steam_manifests(root: &Path) -> Vec<String> {
    let mut folders = vec![root.to_path_buf()];
    if let Ok(list) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        folders.extend(steam_folders(&list));
    }
    let mut found = Vec::new();
    for folder in folders {
        for entry in std::fs::read_dir(folder.join("steamapps")).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if !file.starts_with("appmanifest_") || !file.ends_with(".acf") {
                continue;
            }
            found.extend(std::fs::read_to_string(entry.path()));
        }
    }
    found
}

fn steam_games(root: &Path) -> Vec<Game> {
    let named = |text: String| {
        let name = value(&text, "name")?;
        let (kind, exe) = known(&name);
        Some(Game { name, exe, kind })
    };
    steam_manifests(root).into_iter().filter_map(named).collect()
}

/// The number Steam knows each of those games by, and its name.
pub fn steam_names(root: &Path) -> Vec<(String, String)> {
    steam_manifests(root).iter().filter_map(|t| Some((value(t, "appid")?, value(t, "name")?))).collect()
}

fn epic_games() -> Vec<Game> {
    let Some(data) = std::env::var_os("ProgramData") else { return Vec::new() };
    let dir = PathBuf::from(data).join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
    let mut games = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.path().extension().is_none_or(|e| e != "item") {
            continue;
        }
        let Some(item) = std::fs::read(entry.path()).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { continue };
        let Some(name) = item["DisplayName"].as_str().filter(|n| !n.is_empty()) else { continue };
        let exe = item["LaunchExecutable"].as_str().and_then(|p| p.rsplit(['/', '\\']).next()).filter(|e| e.to_lowercase().ends_with(".exe")).map(str::to_string);
        let (kind, known_exe) = known(name);
        games.push(Game { name: name.to_string(), exe: known_exe.or(exe), kind });
    }
    games
}

/// Tidies a list of what was found: no tools, each game once, in name order.
fn tidy(mut games: Vec<Game>) -> Vec<Game> {
    games.retain(|g| {
        let lower = g.name.to_lowercase();
        !NOT_GAMES.iter().any(|w| lower.contains(w))
    });
    games.sort_by_key(|g| g.name.to_lowercase());
    games.dedup_by_key(|g| g.name.to_lowercase());
    games
}

/// The games installed through Steam and the Epic Games launcher.
pub fn installed() -> Vec<Game> {
    let mut games = steam_root().map(|r| steam_games(&r)).unwrap_or_default();
    games.extend(epic_games());
    tidy(games)
}

fn key(vk: u16) -> Binding {
    Binding { actions: vec![Action::Key { vk }], ..Default::default() }
}

/// A profile to start from for a kind of game, following the keys such games use out of the box.
/// It is a starting point: a game with other keys needs the matching buttons changed.
#[allow(non_snake_case)]
pub fn starter(kind: Kind, name: &str) -> Profile {
    let (W, A, S, D): (u16, u16, u16, u16) = (0x57, 0x41, 0x53, 0x44);
    let (LEFT_CLICK, RIGHT_CLICK, SPACE, SHIFT, CTRL, ESC, TAB): (u16, u16, u16, u16, u16, u16, u16) = (0x01, 0x02, 0x20, 0xA0, 0xA2, 0x1B, 0x09);
    let mut p = Profile { name: name.to_string(), ..Default::default() };
    let set = &mut p.sets[0];
    let (left, right) = { let (l, r) = set.sticks.split_at_mut(1); (&mut l[0], &mut r[0]) };
    right.mode = StickMode::Mouse;
    left.mode = StickMode::Keys;
    left.left = key(A);
    left.right = key(D);
    let mut buttons: Vec<(Btn, u16)> = vec![(Btn::Start, ESC), (Btn::Back, TAB)];
    match kind {
        Kind::Shooter | Kind::Action => {
            left.eight_way = true;
            left.up = key(W);
            left.down = key(S);
            set.triggers[1].binding = key(LEFT_CLICK);
            set.triggers[0].binding = key(RIGHT_CLICK);
            buttons.extend([(Btn::A, SPACE), (Btn::B, CTRL), (Btn::LStick, SHIFT), (Btn::LB, 0x51), (Btn::DUp, 0x31), (Btn::DRight, 0x32), (Btn::DDown, 0x33), (Btn::DLeft, 0x34)]);
            if kind == Kind::Shooter {
                // Reload, use, grenade, melee.
                buttons.extend([(Btn::X, 0x52), (Btn::Y, 0x45), (Btn::RB, 0x47), (Btn::RStick, 0x56)]);
            } else {
                buttons.extend([(Btn::X, 0x45), (Btn::Y, 0x46), (Btn::RB, 0x52)]);
            }
        }
        Kind::Driving => {
            left.eight_way = false;
            set.triggers[1].binding = key(W);
            set.triggers[0].binding = key(S);
            // Handbrake, gears up and down, reset.
            buttons.extend([(Btn::A, SPACE), (Btn::B, SHIFT), (Btn::X, CTRL), (Btn::Y, 0x52)]);
        }
    }
    for (b, vk) in buttons {
        set.buttons.insert(b, key(vk));
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steams_files_give_up_their_folders_and_names() {
        let list = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}";
        assert_eq!(steam_folders(list), [PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("D:\\Games")]);
        let game = "\"AppState\"\n{\n\t\"appid\"\t\t\"252490\"\n\t\"name\"\t\t\"Rust\"\n\t\"installdir\"\t\t\"Rust\"\n}";
        assert_eq!(value(game, "name").as_deref(), Some("Rust"));
        assert_eq!(value(game, "AppID").as_deref(), Some("252490"));
        assert_eq!(value(game, "missing"), None);
        assert_eq!(quoted("\t\"name\"\t\t\"Say \\\"hi\\\"\""), ["name", "Say \"hi\""]);
    }

    #[test]
    fn a_game_is_known_by_a_whole_word_in_its_name() {
        assert_eq!(known("Tom Clancy's Rainbow Six\u{ae} Siege X"), (Kind::Shooter, Some("RainbowSix.exe".into())));
        assert_eq!(known("Rust"), (Kind::Shooter, Some("RustClient.exe".into())));
        assert_eq!(known("Trust Issues"), (Kind::Action, None));
        assert_eq!(known("Forza Horizon 5"), (Kind::Driving, None));
        assert_eq!(known("Some Game Nobody Knows"), (Kind::Action, None));
    }

    #[test]
    fn tools_are_left_out_and_a_game_is_listed_once() {
        let g = |name: &str| Game { name: name.into(), exe: None, kind: Kind::Action };
        let games = tidy(vec![g("Rust"), g("Steamworks Common Redistributables"), g("Apex Legends"), g("rust"), g("Proton 9.0")]);
        assert_eq!(games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Apex Legends", "Rust"]);
    }

    #[test]
    fn every_starter_moves_looks_and_has_its_main_buttons() {
        for kind in [Kind::Shooter, Kind::Action, Kind::Driving] {
            let p = starter(kind, "Game");
            let set = &p.sets[0];
            assert_eq!((p.name.as_str(), set.sticks[0].mode, set.sticks[1].mode), ("Game", StickMode::Keys, StickMode::Mouse));
            assert!(!set.sticks[0].left.is_empty() && !set.triggers[0].binding.is_empty() && !set.triggers[1].binding.is_empty());
            assert!(set.buttons.len() >= 6 && set.buttons.values().all(|b| !b.is_empty()));
            assert_eq!(set.sticks[0].up.is_empty(), kind == Kind::Driving);
        }
    }
}
