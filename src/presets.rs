//! Ready-made macros for specific games: chat, single-player cheats and console commands, capture
//! and QoL shortcuts. The one mechanic (Rocket League Horse Dash) is labelled for offline practice only.
//! Key choices assume each game's default keyboard bindings; users can edit any step after adding.

use crate::model::MacroStep;

pub struct PresetMacro {
    pub name: &'static str,
    pub description: &'static str,
    pub steps: Vec<MacroStep>,
}

pub struct GamePreset {
    pub game: &'static str,
    pub note: &'static str,
    pub macros: Vec<PresetMacro>,
}

const SHIFT: u16 = 0xA0;

/// Key presses for plain ASCII text (letters, digits, space and common punctuation, US layout).
/// Uses real key taps instead of Unicode text so games that read raw keys still see it.
pub fn type_keys(text: &str) -> Vec<MacroStep> {
    let mut out = Vec::new();
    for ch in text.chars() {
        let (vk, shift) = match ch {
            'a'..='z' => (ch.to_ascii_uppercase() as u16, false),
            'A'..='Z' => (ch as u16, true),
            '0'..='9' => (ch as u16, false),
            ' ' => (0x20, false),
            '/' => (0xBF, false),
            '.' => (0xBE, false),
            ',' => (0xBC, false),
            '-' => (0xBD, false),
            '_' => (0xBD, true),
            '!' => (0x31, true),
            '?' => (0xBF, true),
            '\'' => (0xDE, false),
            _ => continue,
        };
        if shift {
            out.push(MacroStep::Down { vk: SHIFT });
            out.push(MacroStep::Tap { vk });
            out.push(MacroStep::Up { vk: SHIFT });
        } else {
            out.push(MacroStep::Tap { vk });
        }
        out.push(MacroStep::Wait { ms: 12 });
    }
    out
}

fn tap(vk: u16) -> MacroStep {
    MacroStep::Tap { vk }
}

fn wait(ms: u32) -> MacroStep {
    MacroStep::Wait { ms }
}

/// Open a console/chat with `open`, type `text`, press Enter.
fn console(open: u16, text: &str) -> Vec<MacroStep> {
    let mut s = vec![tap(open), wait(150)];
    s.extend(type_keys(text));
    s.push(wait(40));
    s.push(tap(0x0D));
    s
}

/// Rocket League quick chat on keyboard: category key 1-4, then message key 1-4.
fn rl_chat(category: u16, message: u16) -> Vec<MacroStep> {
    vec![tap(0x30 + category), wait(60), tap(0x30 + message)]
}

/// Hold a chord briefly, then release in reverse.
fn chord(keys: &[u16], hold_ms: u32) -> Vec<MacroStep> {
    let mut s: Vec<MacroStep> = keys.iter().map(|k| MacroStep::Down { vk: *k }).collect();
    s.push(wait(hold_ms));
    s.extend(keys.iter().rev().map(|k| MacroStep::Up { vk: *k }));
    s
}

const TILDE: u16 = 0xC0;
const ENTER: u16 = 0x0D;
const T_KEY: u16 = 0x54;

const RIGHT_MOUSE: u16 = 0x02;
const W_KEY: u16 = 0x57;
const S_KEY: u16 = 0x53;
const E_KEY: u16 = 0x45;

fn hold(vk: u16) -> MacroStep {
    MacroStep::Down { vk }
}

fn release(vk: u16) -> MacroStep {
    MacroStep::Up { vk }
}

/// Rocket League Horse Dash for offline Free Play testing. Expects Right Mouse = Jump, W = Pitch Down,
/// S = Pitch Up, E = Air Roll Right. One step per action so every timing stays editable.
fn rl_horse_dash() -> Vec<MacroStep> {
    vec![
        // Opening (runs once).
        hold(RIGHT_MOUSE),
        wait(100), // initial jump hold
        release(RIGHT_MOUSE),
        hold(W_KEY),
        wait(50), // initial pitch
        release(W_KEY),
        hold(E_KEY),
        wait(50), // initial air roll
        release(E_KEY),
        wait(1000), // delay before the first dash
        // S/W dash block (steps 11-24), twice.
        MacroStep::RepeatStart { times: 2 },
        hold(S_KEY),
        hold(RIGHT_MOUSE),
        wait(64), // jump with S
        release(S_KEY),
        release(RIGHT_MOUSE),
        wait(64), // gap before the W dash
        hold(W_KEY),
        hold(RIGHT_MOUSE),
        wait(64), // jump with W
        release(W_KEY),
        release(RIGHT_MOUSE),
        wait(74), // step 23: gap before the next S dash (64 ms + 10 ms loop pause)
        MacroStep::RepeatEnd,
    ]
}

pub fn library() -> Vec<GamePreset> {
    vec![
        GamePreset {
            game: "Rocket League",
            note: "Quick chat uses the default keyboard quick chat (category 1-4, then message 1-4); check the order in your game's Quick Chat settings. Horse Dash is for offline Free Play testing only; don't use automated mechanics in online matches.",
            macros: vec![
                PresetMacro { name: "Nice shot!", description: "Compliments → Nice shot!", steps: rl_chat(2, 1) },
                PresetMacro { name: "Great pass!", description: "Compliments → Great pass!", steps: rl_chat(2, 2) },
                PresetMacro { name: "Thanks!", description: "Compliments → Thanks!", steps: rl_chat(2, 3) },
                PresetMacro { name: "What a save!", description: "Compliments → What a save!", steps: rl_chat(2, 4) },
                PresetMacro { name: "I got it!", description: "Information → I got it!", steps: rl_chat(1, 1) },
                PresetMacro { name: "Need boost!", description: "Information → Need boost!", steps: rl_chat(1, 2) },
                PresetMacro { name: "Sorry!", description: "Apologies → Sorry!", steps: rl_chat(4, 4) },
                PresetMacro { name: "Close one!", description: "Reactions → Close one!", steps: rl_chat(3, 4) },
                PresetMacro {
                    name: "Horse Dash",
                    description: "For offline Free Play testing. Expects Right Mouse = Jump, W = Pitch Down, S = Pitch Up, E = Air Roll Right. Jump, pitch and air roll once, wait 1 s, then two S/W dashes (64 ms jump holds). Experimental timings, not a guaranteed setup: if the chain breaks, try adjusting step 23 (Wait 74 ms, the gap before the next S dash) first.",
                    steps: rl_horse_dash(),
                },
            ],
        },
        GamePreset {
            game: "GTA V (Story Mode)",
            note: "Cheats typed into the PC cheat console (~). Story Mode only; they don't work in GTA Online. Cheats disable achievements for that session.",
            macros: vec![
                PresetMacro { name: "Invincibility", description: "PAINKILLER: invincible for 5 minutes", steps: console(TILDE, "painkiller") },
                PresetMacro { name: "Max health & armor", description: "TURTLE: refill health and armor", steps: console(TILDE, "turtle") },
                PresetMacro { name: "Lower wanted level", description: "LAWYERUP: remove a wanted star", steps: console(TILDE, "lawyerup") },
                PresetMacro { name: "Super jump", description: "HOPTOIT: super jump", steps: console(TILDE, "hoptoit") },
                PresetMacro { name: "Fast run", description: "CATCHME: run faster", steps: console(TILDE, "catchme") },
                PresetMacro { name: "Skyfall", description: "SKYFALL: drop from the sky", steps: console(TILDE, "skyfall") },
                PresetMacro { name: "Change weather", description: "MAKEITRAIN: cycle the weather", steps: console(TILDE, "makeitrain") },
            ],
        },
        GamePreset {
            game: "Skyrim Special Edition",
            note: "Console commands (~). Single-player only. Using the console can disable achievements without a mod.",
            macros: vec![
                PresetMacro { name: "God mode", description: "tgm: toggle god mode", steps: console(TILDE, "tgm") },
                PresetMacro { name: "No clip", description: "tcl: toggle collision", steps: console(TILDE, "tcl") },
                PresetMacro { name: "Toggle HUD", description: "tm: hide or show menus and HUD (great for screenshots)", steps: console(TILDE, "tm") },
                PresetMacro { name: "Free camera", description: "tfc: toggle free-fly camera", steps: console(TILDE, "tfc") },
                PresetMacro { name: "Add 1000 gold", description: "player.additem f 1000", steps: console(TILDE, "player.additem f 1000") },
            ],
        },
        GamePreset {
            game: "Minecraft (Java)",
            note: "Chat commands (T opens chat). Commands need cheats enabled in single-player, or permission on a server.",
            macros: vec![
                PresetMacro { name: "Set time to day", description: "/time set day", steps: console(T_KEY, "/time set day") },
                PresetMacro { name: "Clear weather", description: "/weather clear", steps: console(T_KEY, "/weather clear") },
                PresetMacro { name: "Creative mode", description: "/gamemode creative", steps: console(T_KEY, "/gamemode creative") },
                PresetMacro { name: "Survival mode", description: "/gamemode survival", steps: console(T_KEY, "/gamemode survival") },
                PresetMacro { name: "Go home", description: "/home (servers with a home plugin)", steps: console(T_KEY, "/home") },
                PresetMacro { name: "Screenshot", description: "F2", steps: vec![tap(0x71)] },
            ],
        },
        GamePreset {
            game: "Stardew Valley",
            note: "Single-player and co-op. The animation cancel presses R, Right Shift and Delete together, the combo the community uses.",
            macros: vec![
                PresetMacro { name: "Animation cancel", description: "R + Right Shift + Delete at once", steps: chord(&[0x52, 0xA1, 0x2E], 30) },
            ],
        },
        GamePreset {
            game: "Windows capture",
            note: "Works in any game. Uses Windows' built-in Game Bar and Snipping Tool shortcuts.",
            macros: vec![
                PresetMacro { name: "Clip last 30 seconds", description: "Win + Alt + G (Game Bar must be enabled)", steps: chord(&[0x5B, 0xA4, 0x47], 40) },
                PresetMacro { name: "Start / stop recording", description: "Win + Alt + R", steps: chord(&[0x5B, 0xA4, 0x52], 40) },
                PresetMacro { name: "Game Bar screenshot", description: "Win + Alt + Print Screen", steps: chord(&[0x5B, 0xA4, 0x2C], 40) },
                PresetMacro { name: "Snip a region", description: "Win + Shift + S", steps: chord(&[0x5B, 0xA0, 0x53], 40) },
            ],
        },
        GamePreset {
            game: "Chat (any game)",
            note: "Opens chat with Enter, types the message and sends it. Change the open key if your game uses another one.",
            macros: vec![
                PresetMacro { name: "Type gg", description: "Enter, gg, Enter", steps: console(ENTER, "gg") },
                PresetMacro { name: "Type glhf", description: "Enter, glhf, Enter", steps: console(ENTER, "glhf") },
                PresetMacro { name: "Type brb", description: "Enter, brb, Enter", steps: console(ENTER, "brb") },
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_with_shift_and_slash() {
        let s = type_keys("/Ab");
        assert_eq!(s[0], MacroStep::Tap { vk: 0xBF });
        assert!(s.contains(&MacroStep::Down { vk: SHIFT }));
        assert!(s.contains(&MacroStep::Tap { vk: 0x42 }));
    }

    #[test]
    fn every_preset_has_steps_and_balanced_holds() {
        for g in library() {
            assert!(!g.macros.is_empty(), "{}", g.game);
            for m in &g.macros {
                assert!(!m.steps.is_empty(), "{} / {}", g.game, m.name);
                let mut held: Vec<u16> = Vec::new();
                for s in &m.steps {
                    match s {
                        MacroStep::Down { vk } => held.push(*vk),
                        MacroStep::Up { vk } => held.retain(|v| v != vk),
                        _ => {}
                    }
                }
                assert!(held.is_empty(), "{} / {} leaves keys held", g.game, m.name);
            }
        }
    }

    use crate::mapping::Sink;
    use crate::model::WheelDir;
    use crate::output::{Control, run_steps};

    /// Records key and mouse-button events; optionally cancels after N presses.
    #[derive(Default)]
    struct Rec {
        events: Vec<(u16, bool)>,
        cancel_after: Option<(usize, Control)>,
    }
    impl Sink for Rec {
        fn key(&mut self, vk: u16, down: bool) {
            self.events.push((vk, down));
            if let Some((n, ctl)) = &self.cancel_after {
                if self.events.iter().filter(|e| e.1).count() >= *n {
                    ctl.cancel();
                }
            }
        }
        fn wheel(&mut self, _: WheelDir, _: i32) {}
        fn mouse_move(&mut self, _: i32, _: i32) {}
        fn mouse_abs(&mut self, _: f32, _: f32) {}
        fn text(&mut self, _: &str) {}
        fn run(&mut self, _: &str) {}
        fn run_macro(&mut self, _: &[MacroStep]) {}
        fn run_macro_ref(&mut self, _: &str) {}
    }

    fn nothing_held(events: &[(u16, bool)]) -> bool {
        let mut held: Vec<u16> = Vec::new();
        for (vk, down) in events {
            if *down {
                held.push(*vk);
            } else {
                held.retain(|v| v != vk);
            }
        }
        held.is_empty()
    }

    fn horse_dash() -> PresetMacro {
        library()
            .into_iter()
            .find(|g| g.game == "Rocket League")
            .and_then(|g| g.macros.into_iter().find(|m| m.name == "Horse Dash"))
            .expect("Horse Dash preset under Rocket League")
    }

    #[test]
    fn horse_dash_steps_in_order() {
        use MacroStep::*;
        let (rmb, w, s, e) = (RIGHT_MOUSE, W_KEY, S_KEY, E_KEY);
        let expected = vec![
            Down { vk: rmb }, Wait { ms: 100 }, Up { vk: rmb },
            Down { vk: w }, Wait { ms: 50 }, Up { vk: w },
            Down { vk: e }, Wait { ms: 50 }, Up { vk: e },
            Wait { ms: 1000 },
            RepeatStart { times: 2 },
            Down { vk: s }, Down { vk: rmb }, Wait { ms: 64 }, Up { vk: s }, Up { vk: rmb }, Wait { ms: 64 },
            Down { vk: w }, Down { vk: rmb }, Wait { ms: 64 }, Up { vk: w }, Up { vk: rmb }, Wait { ms: 74 },
            RepeatEnd,
        ];
        assert_eq!(horse_dash().steps, expected);
    }

    #[test]
    fn horse_dash_opening_once_block_twice_nothing_held() {
        let m = horse_dash();
        let mut r = Rec::default();
        run_steps(&m.steps, &mut r, &Control::new(false));
        let presses: Vec<u16> = r.events.iter().filter(|e| e.1).map(|e| e.0).collect();
        let opening = [RIGHT_MOUSE, W_KEY, E_KEY];
        let block = [S_KEY, RIGHT_MOUSE, W_KEY, RIGHT_MOUSE];
        let expected: Vec<u16> = opening.iter().chain(block.iter()).chain(block.iter()).copied().collect();
        assert_eq!(presses, expected, "opening once, then the S/W block exactly twice");
        assert!(nothing_held(&r.events), "every key and mouse button released after completion");
    }

    #[test]
    fn macro_text_round_trips_with_notes() {
        let mut steps = horse_dash().steps;
        steps.insert(0, MacroStep::Note { text: "Opening: jump, pitch, roll".into() });
        let m = crate::model::MacroDef { name: "Shared".into(), steps, repeat: 2, hotkey: None };
        let text = serde_json::to_string_pretty(&m).unwrap();
        let back: crate::model::MacroDef = serde_json::from_str(&text).unwrap();
        assert_eq!(back, m);
        // A note does nothing when played.
        let mut r = Rec::default();
        run_steps(&back.steps, &mut r, &Control::new(false));
        assert!(nothing_held(&r.events));
    }

    #[test]
    fn horse_dash_timeline() {
        use crate::model::{timeline, HoldBar};
        let (bars, total) = timeline(&horse_dash().steps);
        let bar = |vk, start, end| HoldBar { vk, start, end };
        // Opening, then the first and second S/W dashes (block length 64 + 64 + 64 + 74 = 266 ms).
        assert!(bars.contains(&bar(RIGHT_MOUSE, 0, 100)));
        assert!(bars.contains(&bar(W_KEY, 100, 150)));
        assert!(bars.contains(&bar(E_KEY, 150, 200)));
        assert!(bars.contains(&bar(S_KEY, 1200, 1264)));
        assert!(bars.contains(&bar(W_KEY, 1328, 1392)));
        assert!(bars.contains(&bar(S_KEY, 1466, 1530)));
        assert_eq!(bars.len(), 3 + 4 * 2);
        assert_eq!(total, 1200 + 2 * 266);
        assert_eq!(total, crate::model::MacroDef { steps: horse_dash().steps, ..Default::default() }.duration_ms());
    }

    #[test]
    fn horse_dash_cancel_at_any_press_releases_everything() {
        let m = horse_dash();
        let total = m.steps.iter().filter(|s| matches!(s, MacroStep::Down { .. })).count() + 4; // block runs twice
        for n in 1..=total {
            let ctl = Control::new(true);
            let mut r = Rec { cancel_after: Some((n, ctl.clone())), ..Default::default() };
            run_steps(&m.steps, &mut r, &ctl);
            assert!(nothing_held(&r.events), "cancel after press {n} left something held: {:?}", r.events);
        }
    }
}
